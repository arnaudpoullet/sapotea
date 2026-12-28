//! What a carrier does with the parcels that shoppers send. Once one is checked, the shopper gets the
//! rest of their money, and later problems are the carrier's.

use crate::auth::middleware::require_permission;
use crate::error::{ApiError, Ids, JsonBody, Params};
use crate::handlers::requests::{begin, commit};
use crate::notifications::{self, Notification};
use crate::services::Services;
use crate::{audit, fail};
use axum::extract::Extension;
use axum::http::StatusCode;
use axum::middleware::from_fn_with_state;
use axum::routing::{get, post};
use axum::{Json, Router};
use common::dal::audit::NewAuditEntry;
use common::dal::differences::{self, Changed};
use common::dal::orders;
use common::dal::parcels::{self, Locked};
use common::dal::{payouts, pricing, shippings};
use common::model::access::{Permission, SiteScope};
use common::model::audit::AuditAction;
use common::model::auth::AuthUser;
use common::model::enums::{ExpeditionStatus, ParcelStatus, ProblemKind, ProblemOutcome, RequestStatus};
use common::model::error::ErrorCode;
use common::model::organisation::Membership;
use common::model::parcel::{Arrival, CarrierParcel, Contents, Loss, NewProblem, ParcelCheck, ParcelView, is_valid_note};
use common::model::pricing::Parcel;
use common::routes::{PATH_PARCEL_ARRIVAL, PATH_PARCEL_CHECK, PATH_PARCEL_PROBLEM, PATH_PARCELS, PATH_REQUEST_LOSS, PATH_REQUEST_WAIVER};
use serde::Deserialize;
use sqlx::PgConnection;
use uuid::Uuid;

const PAGE_SIZE: i64 = 50;
/// Keeps the offset from overflowing.
const MAX_PAGE: i64 = 1_000_000;

/// Nested in an organisation, behind `require_member`.
pub fn parcel_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    let view = Router::new().route(PATH_PARCELS, get(list)).layer(from_fn_with_state(Permission::ParcelsView, require_permission));
    Router::new()
        .route(PATH_PARCEL_ARRIVAL, post(arrive))
        .route(PATH_PARCEL_CHECK, post(check))
        .route(PATH_PARCEL_PROBLEM, post(report))
        .layer(from_fn_with_state(Permission::ParcelsCheck, require_permission))
        .merge(view)
}

pub fn admin_parcel_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route(PATH_REQUEST_LOSS, post(lose)).route(PATH_REQUEST_WAIVER, post(waive))
}

#[derive(Deserialize)]
struct Filter {
    view: ParcelView,
    #[serde(default)]
    search: String,
    #[serde(default)]
    page: i64,
}

async fn list(
    Extension(services): Extension<Services>,
    Extension(membership): Extension<Membership>,
    Params(Filter { view, search, page }): Params<Filter>,
) -> Result<Json<Vec<CarrierParcel>>, ApiError> {
    // Postgres refuses this character with an error.
    if search.contains('\0') {
        return Err(ErrorCode::InvalidValue.into());
    }
    let list = parcels::of_carrier(&services.pool, &membership, view, search.trim(), page.clamp(0, MAX_PAGE), PAGE_SIZE)
        .await
        .map_err(|error| fail!("parcels.list", error))?;
    Ok(Json(list))
}

/// A parcel of this carrier. Once a site has it, only the members of that site find it.
pub async fn lock(connection: &mut PgConnection, membership: &Membership, item_id: Uuid) -> Result<Locked, ApiError> {
    let item = parcels::lock(connection, item_id).await.map_err(|error| fail!("parcels.lock", error, %item_id))?;
    let is_visible = |item: &Locked| match (&membership.access.sites, item.site_id) {
        (SiteScope::Only(sites), Some(site_id)) => sites.contains(&site_id),
        _ => true,
    };
    let own = item.filter(|item| item.carrier_id == membership.organisation_id && is_visible(item));
    Ok(own.ok_or(ErrorCode::NotFound)?)
}

/// The parcel can only be where this member works, in the country of its store.
async fn check_site(connection: &mut PgConnection, membership: &Membership, item: &Locked, site_id: Uuid) -> Result<(), ApiError> {
    let is_allowed = match &membership.access.sites {
        SiteScope::All => true,
        SiteScope::Only(sites) => sites.contains(&site_id),
    };
    let receives = parcels::receives(connection, item, site_id).await.map_err(|error| fail!("parcels.site", error, %site_id))?;
    if is_allowed && receives { Ok(()) } else { Err(ErrorCode::InvalidValue.into()) }
}

async fn arrive(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Extension(membership): Extension<Membership>,
    Ids((_, item_id)): Ids<(Uuid, Uuid)>,
    JsonBody(Arrival { site_id }): JsonBody<Arrival>,
) -> Result<StatusCode, ApiError> {
    let mut transaction = begin(&services).await?;
    let item = lock(&mut transaction, &membership, item_id).await?;
    if item.status == ParcelStatus::Received {
        return Err(ErrorCode::Outdated.into());
    }
    check_site(&mut transaction, &membership, &item, site_id).await?;
    parcels::put_at(&mut transaction, item_id, site_id, user.id)
        .await
        .map_err(|error| fail!("parcels.arrive", error, %item_id))?;
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn measured(connection: &mut PgConnection, contents: &Contents) -> Result<Parcel, ApiError> {
    let catalogue = pricing::catalogue(connection).await.map_err(|error| fail!("parcels.catalogue", error))?;
    let is_known = catalogue.goods_types.iter().any(|goods_type| goods_type.id == contents.goods_type_id);
    let size = catalogue.package_sizes.iter().find(|size| size.id == contents.package_size_id);
    let size = size.filter(|size| is_known && (1..=size.max_weight_g).contains(&contents.weight_g));
    Ok(size.ok_or(ErrorCode::InvalidValue)?.parcel(contents.goods_type_id, contents.weight_g))
}

/// It is the right item, in good condition. Checking again corrects what was measured.
async fn check(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Extension(membership): Extension<Membership>,
    Ids((_, item_id)): Ids<(Uuid, Uuid)>,
    JsonBody(ParcelCheck { site_id, contents }): JsonBody<ParcelCheck>,
) -> Result<StatusCode, ApiError> {
    let mut transaction = begin(&services).await?;
    let item = lock(&mut transaction, &membership, item_id).await?;
    let request_id = item.request_id;
    check_site(&mut transaction, &membership, &item, site_id).await?;
    let parcel = measured(&mut transaction, &contents).await?;
    let order = orders::lock(&mut transaction, request_id)
        .await
        .map_err(|error| fail!("parcels.check.order", error, %request_id))?
        .ok_or(ErrorCode::NotFound)?;
    // Once it joined an expedition, it is packed.
    if order.status != RequestStatus::Ordered || journey(&mut transaction, item_id).await?.is_some() {
        return Err(ErrorCode::Outdated.into());
    }
    let terms = differences::terms(&mut *transaction, request_id)
        .await
        .map_err(|error| fail!("parcels.check.terms", error, %request_id))?
        .ok_or(ErrorCode::NoPrice)?;
    let quote = terms.card.quote(&parcel, terms.delivery_mode, terms.city_id).ok_or(ErrorCode::NoPrice)?;
    parcels::receive(&mut transaction, item_id, site_id, &contents, user.id)
        .await
        .map_err(|error| fail!("parcels.check", error, %item_id))?;
    parcels::close_problem(&mut *transaction, item_id, ProblemOutcome::Checked, user.id)
        .await
        .map_err(|error| fail!("parcels.check.problem", error, %item_id))?;
    let changed = differences::change(&mut transaction, &order, &quote, &terms.currency)
        .await
        .map_err(|error| fail!("parcels.check.difference", error, %request_id))?;
    let product = order.product;
    let is_first = item.status != ParcelStatus::Received;
    let news = match changed {
        Changed::Checking => return Err(ErrorCode::PaymentChecking.into()),
        Changed::Due(amount) => Some(Notification::DifferenceDue {
            request_id,
            product: product.clone(),
            amount: common::format::money(amount, &terms.currency.code),
        }),
        // They were only told what they had to pay.
        Changed::Cancelled => Some(Notification::ParcelReceived { request_id, product: product.clone() }),
        Changed::Same => is_first.then(|| Notification::ParcelReceived { request_id, product: product.clone() }),
    };
    if let Some(news) = news {
        notifications::queue(&services, &mut transaction, order.customer_id, &news).await?;
    }
    if is_first {
        let balance = payouts::release_balance(&mut transaction, request_id)
            .await
            .map_err(|error| fail!("parcels.check.balance", error, %request_id))?;
        if balance.is_some() {
            let shopper_id = order.shopper_id;
            notifications::queue_for_shopper(&services, &mut transaction, shopper_id, &Notification::BalanceDue { shopper_id, product }).await?;
        }
    }
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn journey(connection: &mut PgConnection, item_id: Uuid) -> Result<Option<ExpeditionStatus>, ApiError> {
    shippings::journey(connection, item_id).await.map_err(|error| fail!("parcels.journey", error, %item_id))
}

/// Stores a problem and tells the shopper, once. Call with the item locked.
pub async fn open_problem(services: &Services, connection: &mut PgConnection, item: &Locked, kind: ProblemKind, note: &str, actor_id: Uuid) -> Result<String, ApiError> {
    if !is_valid_note(note) {
        return Err(ErrorCode::InvalidValue.into());
    }
    let (item_id, request_id) = (item.item_id, item.request_id);
    let order = orders::lock(connection, request_id)
        .await
        .map_err(|error| fail!("parcels.problem.order", error, %request_id))?
        .ok_or(ErrorCode::NotFound)?;
    if order.status != RequestStatus::Ordered {
        return Err(ErrorCode::Outdated.into());
    }
    let is_new = parcels::open_problem(connection, item_id, kind, note.trim(), actor_id)
        .await
        .map_err(|error| fail!("parcels.problem", error, %item_id))?;
    // They don't pay for the transport of what does not arrive in good condition.
    let is_refunded = kind != ProblemKind::WrongItem && differences::cancel(connection, &order).await.map_err(|error| fail!("parcels.problem.difference", error, %request_id))?;
    if is_refunded {
        let product = order.product.clone();
        notifications::queue(services, connection, order.customer_id, &Notification::PaymentRefunded { request_id, product }).await?;
    }
    if is_new {
        let shopper_id = order.shopper_id;
        let problem = Notification::ParcelProblem {
            shopper_id,
            product: order.product,
            kind,
            note: note.into(),
        };
        notifications::queue_for_shopper(services, connection, shopper_id, &problem).await?;
    }
    Ok(order.reference)
}

async fn report(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Extension(membership): Extension<Membership>,
    Ids((_, item_id)): Ids<(Uuid, Uuid)>,
    JsonBody(NewProblem { kind, note, site_id }): JsonBody<NewProblem>,
) -> Result<StatusCode, ApiError> {
    let mut transaction = begin(&services).await?;
    let item = lock(&mut transaction, &membership, item_id).await?;
    if kind == ProblemKind::WrongItem && item.status == ParcelStatus::Received {
        return Err(ErrorCode::Outdated.into());
    }
    // On its way, no warehouse has it.
    let has_left = journey(&mut transaction, item_id).await?.is_some_and(|status| status != ExpeditionStatus::Planned);
    if kind != ProblemKind::Lost && !has_left {
        let site_id = site_id.ok_or(ErrorCode::InvalidValue)?;
        check_site(&mut transaction, &membership, &item, site_id).await?;
        parcels::put_at(&mut transaction, item_id, site_id, user.id)
            .await
            .map_err(|error| fail!("parcels.report.site", error, %item_id))?;
    }
    open_problem(&services, &mut transaction, &item, kind, &note, user.id).await?;
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// An admin knows that the parcel will not come.
async fn lose(Extension(services): Extension<Services>, Extension(admin): Extension<AuthUser>, Ids(request_id): Ids<Uuid>, JsonBody(Loss { note }): JsonBody<Loss>) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    let item_id = parcels::item_of(&mut *transaction, request_id)
        .await
        .map_err(|error| fail!("parcels.lose.item", error, %request_id))?
        .ok_or(ErrorCode::Outdated)?;
    let item = parcels::lock(&mut transaction, item_id)
        .await
        .map_err(|error| fail!("parcels.lose.lock", error, %item_id))?
        .ok_or(ErrorCode::NotFound)?;
    let reference = open_problem(&services, &mut transaction, &item, ProblemKind::Lost, &note, admin.id).await?;
    let entry = NewAuditEntry {
        organisation_id: Some(item.carrier_id),
        detail: &reference,
        ..NewAuditEntry::new(admin.id, AuditAction::ParcelLost)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// We pay for the heavier parcel, because its customer is suspended and can't.
async fn waive(Extension(services): Extension<Services>, Extension(admin): Extension<AuthUser>, Ids(request_id): Ids<Uuid>) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    let order = orders::lock(&mut transaction, request_id)
        .await
        .map_err(|error| fail!("parcels.waive.order", error, %request_id))?
        .ok_or(ErrorCode::NotFound)?;
    let is_waived = differences::waive(&mut transaction, &order).await.map_err(|error| fail!("parcels.waive", error, %request_id))?;
    if !is_waived {
        return Err(ErrorCode::Outdated.into());
    }
    let entry = NewAuditEntry {
        organisation_id: Some(order.carrier_id),
        detail: &order.reference,
        ..NewAuditEntry::new(admin.id, AuditAction::DifferenceWaived)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}
