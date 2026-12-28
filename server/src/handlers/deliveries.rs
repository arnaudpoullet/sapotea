//! The last leg: to a home with a courier, or to a pickup point. The customer's code ends it. When it goes
//! wrong, an admin decides.

use crate::auth::middleware::require_permission;
use crate::delivery_code::code;
use crate::error::{ApiError, Ids, JsonBody};
use crate::handlers::parcels::open_problem;
use crate::handlers::requests::{begin, commit};
use crate::notifications::{self, Notification};
use crate::services::Services;
use crate::{audit, fail};
use axum::extract::Extension;
use axum::http::StatusCode;
use axum::middleware::from_fn_with_state;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use common::dal::audit::NewAuditEntry;
use common::dal::shippings::{self, CodeSeed, Locked, Work};
use common::dal::{orders, parcels, requests};
use common::model::access::{Permission, SiteScope};
use common::model::audit::AuditAction;
use common::model::auth::AuthUser;
use common::model::enums::{DeliveryMode, OrganisationKind, OrganisationRole, ParcelStatus, ProblemKind, ProblemOutcome, RequestStatus, ShippingStatus};
use common::model::error::ErrorCode;
use common::model::organisation::Membership;
use common::model::parcel::is_valid_note;
use common::model::request::Destination;
use common::model::shipping::{Assignment, Courier, Delivery, DeliveryCode, DeliveryProblem, FailedDelivery, Hold, Override, Retry};
use common::routes::*;
use sqlx::PgConnection;
use strum::IntoEnumIterator;
use uuid::Uuid;

/// Nested in an organisation, behind `require_member`.
pub fn delivery_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    let only = |permission| from_fn_with_state(permission, require_permission);
    let organise = Router::new()
        .route(PATH_COURIERS, get(couriers))
        .route(PATH_SHIPPINGS, get(all))
        .route(PATH_SHIPPING_COURIER, put(assign))
        .route(PATH_SHIPPING_TRANSFER, post(transfer))
        .layer(only(Permission::TransportManage));
    let pickup = Router::new()
        .route(PATH_PICKUPS, get(pickups))
        .route(PATH_SHIPPING_READY, post(ready))
        .layer(only(Permission::PickupsHandle));
    let courier = Router::new()
        .route(PATH_DELIVERIES, get(own))
        .route(PATH_SHIPPING_START, post(start))
        .route(PATH_SHIPPING_FAILURE, post(fail_delivery))
        .layer(only(Permission::DeliveriesMake));
    // `handles` checks who may.
    Router::new()
        .route(PATH_SHIPPING_DELIVERY, post(deliver))
        .route(PATH_SHIPPING_PROBLEM, post(report))
        .merge(organise)
        .merge(pickup)
        .merge(courier)
}

pub fn admin_delivery_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route(PATH_REQUEST_CODE, post(renew))
        .route(PATH_REQUEST_DELIVERY, post(deliver_without_code))
        .route(PATH_REQUEST_RETRY, post(retry))
        .route(PATH_REQUEST_PROBLEM_END, post(end_problem))
        .route(PATH_REQUEST_LOSS_REFUND, post(refund_loss))
}

/// Those whose roles let them deliver.
fn courier_roles() -> Vec<OrganisationRole> {
    OrganisationRole::iter().filter(|role| role.allows(OrganisationKind::Carrier, Permission::DeliveriesMake)).collect()
}

async fn couriers(Extension(services): Extension<Services>, Extension(membership): Extension<Membership>) -> Result<Json<Vec<Courier>>, ApiError> {
    let couriers = shippings::members(&services.pool, membership.organisation_id, &courier_roles())
        .await
        .map_err(|error| fail!("deliveries.couriers", error))?;
    Ok(Json(couriers))
}

async fn list(services: &Services, membership: &Membership, work: Work<'_>) -> Result<Json<Vec<Delivery>>, ApiError> {
    let mut deliveries = shippings::deliveries(&services.pool, membership.organisation_id, &work)
        .await
        .map_err(|error| fail!("deliveries.list", error))?;
    if matches!(work, Work::PickupPoints(_)) {
        for delivery in &mut deliveries {
            (delivery.home, delivery.position, delivery.phone) = (None, None, None);
        }
    }
    Ok(Json(deliveries))
}

async fn all(Extension(services): Extension<Services>, Extension(membership): Extension<Membership>) -> Result<Json<Vec<Delivery>>, ApiError> {
    list(&services, &membership, Work::All).await
}

async fn own(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, Extension(membership): Extension<Membership>) -> Result<Json<Vec<Delivery>>, ApiError> {
    list(&services, &membership, Work::Courier(user.id)).await
}

async fn pickups(Extension(services): Extension<Services>, Extension(membership): Extension<Membership>) -> Result<Json<Vec<Delivery>>, ApiError> {
    list(&services, &membership, Work::PickupPoints(&membership.access.sites)).await
}

/// A parcel of this carrier that is still to deliver.
async fn lock(connection: &mut PgConnection, membership: &Membership, id: Uuid) -> Result<Locked, ApiError> {
    let shipping = shippings::lock(connection, id).await.map_err(|error| fail!("deliveries.lock", error, %id))?;
    Ok(shipping.filter(|shipping| shipping.carrier_id == membership.organisation_id).ok_or(ErrorCode::NotFound)?)
}

/// Whether this member may hand the parcel over: its courier, or whoever works at its pickup point. Those
/// who organise deliveries may do both.
fn handles(membership: &Membership, user_id: Uuid, shipping: &Locked) -> bool {
    let works_there = |site_id: Uuid| match &membership.access.sites {
        SiteScope::All => true,
        SiteScope::Only(sites) => sites.contains(&site_id),
    };
    match shipping.pickup_point_id {
        Some(site_id) => membership.allows(Permission::PickupsHandle) && works_there(site_id),
        None => membership.allows(Permission::TransportManage) || (membership.allows(Permission::DeliveriesMake) && shipping.courier_id == Some(user_id)),
    }
}

/// Moves on a parcel that is at `from`. Nothing moves while something holds it.
async fn advance(connection: &mut PgConnection, shipping: &Locked, from: ShippingStatus, to: ShippingStatus, actor_id: Uuid) -> Result<(), ApiError> {
    if shipping.request_status != RequestStatus::Ordered || shipping.status != from {
        return Err(ErrorCode::Outdated.into());
    }
    if shipping.hold.is_some() {
        return Err(ErrorCode::ParcelHeld.into());
    }
    let id = shipping.id;
    shippings::set_status(connection, id, to, actor_id).await.map_err(|error| fail!("deliveries.advance", error, %id))
}

/// Tells the customer that they can have their parcel, and the code to give.
async fn send_code(services: &Services, connection: &mut PgConnection, shipping: &Locked, seed: CodeSeed) -> Result<(), ApiError> {
    let (request_id, product) = (shipping.request_id, shipping.product.clone());
    let code = code(&services.token_secret, seed);
    let news = match &shipping.pickup_point {
        Some(place) => Notification::ReadyForPickup {
            request_id,
            product,
            code,
            place: place.clone(),
        },
        None => Notification::OutForDelivery { request_id, product, code },
    };
    notifications::queue(services, connection, shipping.customer_id, &news).await
}

async fn assign(
    Extension(services): Extension<Services>,
    Extension(membership): Extension<Membership>,
    Ids((_, id)): Ids<(Uuid, Uuid)>,
    JsonBody(Assignment { courier_id }): JsonBody<Assignment>,
) -> Result<StatusCode, ApiError> {
    let mut transaction = begin(&services).await?;
    let shipping = lock(&mut transaction, &membership, id).await?;
    let couriers = shippings::members(&mut *transaction, membership.organisation_id, &courier_roles())
        .await
        .map_err(|error| fail!("deliveries.assign.couriers", error))?;
    if shipping.delivery_mode != DeliveryMode::Home || !couriers.iter().any(|courier| courier.user_id == courier_id) {
        return Err(ErrorCode::InvalidValue.into());
    }
    if shipping.request_status != RequestStatus::Ordered || !matches!(shipping.status, ShippingStatus::Arrived | ShippingStatus::Delivering) {
        return Err(ErrorCode::Outdated.into());
    }
    shippings::set_courier(&mut *transaction, id, courier_id)
        .await
        .map_err(|error| fail!("deliveries.assign", error, %id))?;
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The courier leaves with it.
async fn start(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Extension(membership): Extension<Membership>,
    Ids((_, id)): Ids<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let mut transaction = begin(&services).await?;
    let shipping = lock(&mut transaction, &membership, id).await?;
    if shipping.delivery_mode != DeliveryMode::Home || !handles(&membership, user.id, &shipping) {
        return Err(ErrorCode::NotFound.into());
    }
    if shipping.courier_id.is_none() {
        return Err(ErrorCode::Outdated.into());
    }
    advance(&mut transaction, &shipping, ShippingStatus::Arrived, ShippingStatus::Delivering, user.id).await?;
    send_code(&services, &mut transaction, &shipping, shipping.code).await?;
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// It leaves for its pickup point.
async fn transfer(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Extension(membership): Extension<Membership>,
    Ids((_, id)): Ids<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let mut transaction = begin(&services).await?;
    let shipping = lock(&mut transaction, &membership, id).await?;
    if shipping.delivery_mode != DeliveryMode::PickupPoint {
        return Err(ErrorCode::InvalidValue.into());
    }
    advance(&mut transaction, &shipping, ShippingStatus::Arrived, ShippingStatus::Delivering, user.id).await?;
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The pickup point has it.
async fn ready(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Extension(membership): Extension<Membership>,
    Ids((_, id)): Ids<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let mut transaction = begin(&services).await?;
    let shipping = lock(&mut transaction, &membership, id).await?;
    if shipping.delivery_mode != DeliveryMode::PickupPoint || !handles(&membership, user.id, &shipping) {
        return Err(ErrorCode::NotFound.into());
    }
    advance(&mut transaction, &shipping, ShippingStatus::Delivering, ShippingStatus::Ready, user.id).await?;
    send_code(&services, &mut transaction, &shipping, shipping.code).await?;
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The customer has it: the request ends here.
async fn close(services: &Services, connection: &mut PgConnection, shipping: &Locked, actor_id: Uuid) -> Result<(), ApiError> {
    let (request_id, product) = (shipping.request_id, shipping.product.clone());
    shippings::set_status(connection, shipping.id, ShippingStatus::Delivered, actor_id)
        .await
        .map_err(|error| fail!("deliveries.close", error, %request_id))?;
    requests::set_status(connection, request_id, RequestStatus::Closed, Some(actor_id))
        .await
        .map_err(|error| fail!("deliveries.close.request", error, %request_id))?;
    notifications::queue(services, connection, shipping.customer_id, &Notification::ParcelDelivered { request_id, product }).await
}

async fn deliver(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Extension(membership): Extension<Membership>,
    Ids((_, id)): Ids<(Uuid, Uuid)>,
    JsonBody(entered): JsonBody<DeliveryCode>,
) -> Result<StatusCode, ApiError> {
    let mut transaction = begin(&services).await?;
    let shipping = lock(&mut transaction, &membership, id).await?;
    if !handles(&membership, user.id, &shipping) {
        return Err(ErrorCode::NotFound.into());
    }
    let waiting = match shipping.delivery_mode {
        DeliveryMode::Home => ShippingStatus::Delivering,
        DeliveryMode::PickupPoint => ShippingStatus::Ready,
    };
    if shipping.request_status != RequestStatus::Ordered || shipping.status != waiting {
        return Err(ErrorCode::Outdated.into());
    }
    if shipping.hold.is_some() {
        return Err(ErrorCode::ParcelHeld.into());
    }
    if shipping.is_locked {
        return Err(ErrorCode::CodeLocked.into());
    }
    let correct = entered.code.trim() == code(&services.token_secret, shipping.code);
    shippings::record_code(&mut transaction, &shipping, user.id, correct)
        .await
        .map_err(|error| fail!("deliveries.code", error, %id))?;
    if !correct {
        // Saved although the answer is an error: otherwise nobody would ever run out of tries.
        commit(transaction).await?;
        return Err(ErrorCode::WrongCode.into());
    }
    close(&services, &mut transaction, &shipping, user.id).await?;
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The courier could not deliver.
async fn fail_delivery(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Extension(membership): Extension<Membership>,
    Ids((_, id)): Ids<(Uuid, Uuid)>,
    JsonBody(FailedDelivery { reason, note }): JsonBody<FailedDelivery>,
) -> Result<StatusCode, ApiError> {
    if !note.is_empty() && !is_valid_note(&note) {
        return Err(ErrorCode::InvalidValue.into());
    }
    let mut transaction = begin(&services).await?;
    let shipping = lock(&mut transaction, &membership, id).await?;
    if shipping.delivery_mode != DeliveryMode::Home || !handles(&membership, user.id, &shipping) {
        return Err(ErrorCode::NotFound.into());
    }
    if shipping.request_status != RequestStatus::Ordered || shipping.status != ShippingStatus::Delivering {
        return Err(ErrorCode::Outdated.into());
    }
    if shipping.hold.is_some() {
        return Err(ErrorCode::ParcelHeld.into());
    }
    shippings::fail(&mut transaction, id, user.id, reason, note.trim())
        .await
        .map_err(|error| fail!("deliveries.fail", error, %id))?;
    let news = Notification::DeliveryFailed {
        request_id: shipping.request_id,
        product: shipping.product,
        reason,
    };
    notifications::queue(&services, &mut transaction, shipping.customer_id, &news).await?;
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Whoever has the parcel in their hands says that it is damaged, or that it is gone. It stops until an
/// admin decides.
async fn report(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Extension(membership): Extension<Membership>,
    Ids((_, id)): Ids<(Uuid, Uuid)>,
    JsonBody(DeliveryProblem { kind, note }): JsonBody<DeliveryProblem>,
) -> Result<StatusCode, ApiError> {
    let mut transaction = begin(&services).await?;
    let shipping = lock(&mut transaction, &membership, id).await?;
    if !handles(&membership, user.id, &shipping) {
        return Err(ErrorCode::NotFound.into());
    }
    if kind == ProblemKind::WrongItem {
        return Err(ErrorCode::InvalidValue.into());
    }
    let has_it = match shipping.delivery_mode {
        DeliveryMode::Home => matches!(shipping.status, ShippingStatus::Arrived | ShippingStatus::Delivering),
        DeliveryMode::PickupPoint => matches!(shipping.status, ShippingStatus::Delivering | ShippingStatus::Ready),
    };
    if !has_it {
        return Err(ErrorCode::Outdated.into());
    }
    let request_id = shipping.request_id;
    let item_id = parcels::item_of(&mut *transaction, request_id)
        .await
        .map_err(|error| fail!("deliveries.report.item", error, %request_id))?
        .ok_or(ErrorCode::Outdated)?;
    let item = parcels::lock(&mut transaction, item_id)
        .await
        .map_err(|error| fail!("deliveries.report.lock", error, %item_id))?
        .ok_or(ErrorCode::NotFound)?;
    // Refuses an order that is over.
    open_problem(&services, &mut transaction, &item, kind, &note, user.id).await?;
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// What travels for a request that is still to deliver.
async fn lock_request(connection: &mut PgConnection, request_id: Uuid) -> Result<Locked, ApiError> {
    let shipping = shippings::lock_of_request(connection, request_id)
        .await
        .map_err(|error| fail!("deliveries.lock_request", error, %request_id))?;
    Ok(shipping.filter(|shipping| shipping.request_status == RequestStatus::Ordered).ok_or(ErrorCode::Outdated)?)
}

fn entry<'a>(admin: &AuthUser, action: AuditAction, carrier_id: Uuid, reference: &'a str) -> NewAuditEntry<'a> {
    NewAuditEntry {
        organisation_id: Some(carrier_id),
        detail: reference,
        ..NewAuditEntry::new(admin.id, action)
    }
}

/// Another code, after too many wrong ones or if someone else saw it.
async fn renew(Extension(services): Extension<Services>, Extension(admin): Extension<AuthUser>, Ids(request_id): Ids<Uuid>) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    let shipping = lock_request(&mut transaction, request_id).await?;
    let can_be_handed_over = match shipping.delivery_mode {
        DeliveryMode::Home => shipping.status == ShippingStatus::Delivering,
        DeliveryMode::PickupPoint => shipping.status == ShippingStatus::Ready,
    };
    if !can_be_handed_over {
        return Err(ErrorCode::Outdated.into());
    }
    let seed = shippings::renew_code(&mut *transaction, shipping.id)
        .await
        .map_err(|error| fail!("deliveries.renew", error, %request_id))?;
    send_code(&services, &mut transaction, &shipping, seed).await?;
    audit::commit(transaction, &entry(&admin, AuditAction::DeliveryCodeRenewed, shipping.carrier_id, &shipping.reference)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The customer has it, but could not give the code.
async fn deliver_without_code(
    Extension(services): Extension<Services>,
    Extension(admin): Extension<AuthUser>,
    Ids(request_id): Ids<Uuid>,
    JsonBody(Override { reason }): JsonBody<Override>,
) -> Result<StatusCode, ApiError> {
    if !is_valid_note(&reason) {
        return Err(ErrorCode::InvalidValue.into());
    }
    let mut transaction = audit::begin(&services).await?;
    let shipping = lock_request(&mut transaction, request_id).await?;
    if shipping.status < ShippingStatus::Arrived {
        return Err(ErrorCode::Outdated.into());
    }
    // A problem or money that is due must be settled first. Failed attempts don't matter any more.
    if matches!(shipping.hold, Some(Hold::Problem | Hold::Difference)) {
        return Err(ErrorCode::ParcelHeld.into());
    }
    close(&services, &mut transaction, &shipping, admin.id).await?;
    shippings::set_override(&mut *transaction, shipping.id, reason.trim())
        .await
        .map_err(|error| fail!("deliveries.override", error, %request_id))?;
    audit::commit(transaction, &entry(&admin, AuditAction::DeliveryOverridden, shipping.carrier_id, &shipping.reference)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The courier may come again, perhaps to a better address in the same city.
async fn retry(
    Extension(services): Extension<Services>,
    Extension(admin): Extension<AuthUser>,
    Ids(request_id): Ids<Uuid>,
    JsonBody(Retry { address }): JsonBody<Retry>,
) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    let shipping = lock_request(&mut transaction, request_id).await?;
    if shipping.delivery_mode != DeliveryMode::Home || shipping.hold != Some(Hold::Attempts) {
        return Err(ErrorCode::Outdated.into());
    }
    if let Some(address) = address {
        let city_id = address.city_id;
        if city_id != shipping.city_id || !Destination::Home(address.clone()).is_valid() {
            return Err(ErrorCode::InvalidValue.into());
        }
        shippings::set_address(&mut *transaction, request_id, &address)
            .await
            .map_err(|error| fail!("deliveries.retry.address", error, %request_id))?;
    }
    shippings::retry(&mut *transaction, shipping.id).await.map_err(|error| fail!("deliveries.retry", error, %request_id))?;
    audit::commit(transaction, &entry(&admin, AuditAction::DeliveryRetried, shipping.carrier_id, &shipping.reference)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Ends the open problem of a parcel that the carrier has checked before. Until then it is the shopper's to
/// solve. Returns the order, locked.
async fn settle_problem(connection: &mut PgConnection, request_id: Uuid, outcome: ProblemOutcome, admin_id: Uuid) -> Result<orders::Locked, ApiError> {
    let order = orders::lock(connection, request_id)
        .await
        .map_err(|error| fail!("deliveries.problem.order", error, %request_id))?
        .ok_or(ErrorCode::NotFound)?;
    let item_id = parcels::item_of(&mut *connection, request_id)
        .await
        .map_err(|error| fail!("deliveries.problem.item", error, %request_id))?
        .ok_or(ErrorCode::Outdated)?;
    let item = parcels::lock(connection, item_id).await.map_err(|error| fail!("deliveries.problem.lock", error, %item_id))?;
    let is_checked = item.is_some_and(|item| item.status == ParcelStatus::Received);
    if order.status != RequestStatus::Ordered || !is_checked {
        return Err(ErrorCode::Outdated.into());
    }
    let ended = parcels::close_problem(connection, item_id, outcome, admin_id)
        .await
        .map_err(|error| fail!("deliveries.problem", error, %item_id))?;
    if ended { Ok(order) } else { Err(ErrorCode::Outdated.into()) }
}

/// The parcel goes on as it is.
async fn end_problem(Extension(services): Extension<Services>, Extension(admin): Extension<AuthUser>, Ids(request_id): Ids<Uuid>) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    let order = settle_problem(&mut transaction, request_id, ProblemOutcome::DeliveredAnyway, admin.id).await?;
    audit::commit(transaction, &entry(&admin, AuditAction::ProblemEnded, order.carrier_id, &order.reference)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The customer gets everything back. The shopper keeps their money, and the carrier earns nothing.
async fn refund_loss(Extension(services): Extension<Services>, Extension(admin): Extension<AuthUser>, Ids(request_id): Ids<Uuid>) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    let order = settle_problem(&mut transaction, request_id, ProblemOutcome::Refunded, admin.id).await?;
    orders::refund_loss(&mut transaction, &order, admin.id)
        .await
        .map_err(|error| fail!("deliveries.refund", error, %request_id))?;
    let product = order.product.clone();
    notifications::queue(&services, &mut transaction, order.customer_id, &Notification::LossRefunded { request_id, product }).await?;
    audit::commit(transaction, &entry(&admin, AuditAction::LossRefunded, order.carrier_id, &order.reference)).await?;
    Ok(StatusCode::NO_CONTENT)
}
