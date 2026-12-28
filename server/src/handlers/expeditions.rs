//! Expeditions: parcels join one, then travel together.

use crate::auth::middleware::require_permission;
use crate::error::{ApiError, Ids, JsonBody, Params};
use crate::fail;
use crate::handlers::parcels;
use crate::handlers::requests::{begin, commit};
use crate::notifications::{self, Notification};
use crate::services::Services;
use axum::extract::Extension;
use axum::http::StatusCode;
use axum::middleware::from_fn_with_state;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use common::dal::{expeditions, shippings};
use common::model::access::Permission;
use common::model::auth::AuthUser;
use common::model::enums::{ExpeditionStatus, ShippingStatus};
use common::model::error::ErrorCode;
use common::model::expedition::{Expedition, ExpeditionContent, ExpeditionDetails};
use common::model::organisation::Membership;
use common::model::shipping::Label;
use common::routes::{PATH_EXPEDITION, PATH_EXPEDITION_ARRIVAL, PATH_EXPEDITION_DEPARTURE, PATH_EXPEDITION_PARCEL, PATH_EXPEDITIONS, PATH_PARCEL_LABEL};
use serde::Deserialize;
use uuid::Uuid;

const PAGE_SIZE: i64 = 50;
const MAX_PAGE: i64 = 1_000_000;
const MAX_CANDIDATES: i64 = 200;

/// Nested in an organisation, behind `require_member`.
pub fn expedition_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route(PATH_EXPEDITIONS, get(list).post(create))
        .route(PATH_EXPEDITION, get(find).put(update))
        .route(PATH_EXPEDITION_PARCEL, put(join).delete(leave))
        .route(PATH_EXPEDITION_DEPARTURE, post(depart))
        .route(PATH_EXPEDITION_ARRIVAL, post(arrive))
        .route(PATH_PARCEL_LABEL, get(label))
        .layer(from_fn_with_state(Permission::TransportManage, require_permission))
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    page: i64,
}

async fn list(Extension(services): Extension<Services>, Extension(membership): Extension<Membership>, Params(Page { page }): Params<Page>) -> Result<Json<Vec<Expedition>>, ApiError> {
    let list = expeditions::of_carrier(&services.pool, membership.organisation_id, None, page.clamp(0, MAX_PAGE), PAGE_SIZE)
        .await
        .map_err(|error| fail!("expeditions.list", error))?;
    Ok(Json(list))
}

async fn create(Extension(services): Extension<Services>, Extension(membership): Extension<Membership>, JsonBody(details): JsonBody<ExpeditionDetails>) -> Result<(StatusCode, Json<Uuid>), ApiError> {
    if !details.is_valid() {
        return Err(ErrorCode::InvalidValue.into());
    }
    let id = expeditions::create(&services.pool, membership.organisation_id, &details)
        .await
        .map_err(|error| fail!("expeditions.create", error))?;
    Ok((StatusCode::CREATED, Json(id.ok_or(ErrorCode::InvalidValue)?)))
}

async fn find(Extension(services): Extension<Services>, Extension(membership): Extension<Membership>, Ids((_, id)): Ids<(Uuid, Uuid)>) -> Result<Json<ExpeditionContent>, ApiError> {
    let expedition = expeditions::of_carrier(&services.pool, membership.organisation_id, Some(id), 0, 1)
        .await
        .map_err(|error| fail!("expeditions.find", error, %id))?
        .pop()
        .ok_or(ErrorCode::NotFound)?;
    let parcels = expeditions::parcels(&services.pool, id).await.map_err(|error| fail!("expeditions.parcels", error, %id))?;
    let candidates = expeditions::candidates(&services.pool, &membership, id, None, MAX_CANDIDATES)
        .await
        .map_err(|error| fail!("expeditions.candidates", error, %id))?;
    Ok(Json(ExpeditionContent { expedition, parcels, candidates }))
}

async fn update(
    Extension(services): Extension<Services>,
    Extension(membership): Extension<Membership>,
    Ids((_, id)): Ids<(Uuid, Uuid)>,
    JsonBody(details): JsonBody<ExpeditionDetails>,
) -> Result<StatusCode, ApiError> {
    if !details.is_valid() {
        return Err(ErrorCode::InvalidValue.into());
    }
    let updated = expeditions::update(&services.pool, membership.organisation_id, id, &details)
        .await
        .map_err(|error| fail!("expeditions.update", error, %id))?;
    if updated { Ok(StatusCode::NO_CONTENT) } else { Err(ErrorCode::Outdated.into()) }
}

async fn join(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Extension(membership): Extension<Membership>,
    Ids((_, id, item_id)): Ids<(Uuid, Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let mut transaction = begin(&services).await?;
    parcels::lock(&mut transaction, &membership, item_id).await?;
    expeditions::lock(&mut *transaction, membership.organisation_id, id)
        .await
        .map_err(|error| fail!("expeditions.join.lock", error, %id))?
        .ok_or(ErrorCode::NotFound)?;
    let candidate = expeditions::candidates(&mut *transaction, &membership, id, Some(item_id), 1)
        .await
        .map_err(|error| fail!("expeditions.join.candidate", error, %item_id))?
        .pop()
        .ok_or(ErrorCode::Outdated)?;
    if candidate.hold.is_some() {
        return Err(ErrorCode::ParcelHeld.into());
    }
    shippings::join(&mut transaction, item_id, id, user.id)
        .await
        .map_err(|error| fail!("expeditions.join", error, %item_id))?;
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn leave(Extension(services): Extension<Services>, Extension(membership): Extension<Membership>, Ids((_, id, item_id)): Ids<(Uuid, Uuid, Uuid)>) -> Result<StatusCode, ApiError> {
    let mut transaction = begin(&services).await?;
    parcels::lock(&mut transaction, &membership, item_id).await?;
    let left = shippings::leave(&mut *transaction, item_id, id).await.map_err(|error| fail!("expeditions.leave", error, %item_id))?;
    if !left {
        return Err(ErrorCode::Outdated.into());
    }
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn depart(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Extension(membership): Extension<Membership>,
    Ids((_, id)): Ids<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    advance(&services, &membership, id, user.id, ExpeditionStatus::Departed).await
}

async fn arrive(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Extension(membership): Extension<Membership>,
    Ids((_, id)): Ids<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    advance(&services, &membership, id, user.id, ExpeditionStatus::Arrived).await
}

/// Moves an expedition with everything in it, and tells the customers.
async fn advance(services: &Services, membership: &Membership, id: Uuid, actor_id: Uuid, to: ExpeditionStatus) -> Result<StatusCode, ApiError> {
    let leaves = to == ExpeditionStatus::Departed;
    let (from, status) = match leaves {
        true => (ExpeditionStatus::Planned, ShippingStatus::Shipped),
        false => (ExpeditionStatus::Departed, ShippingStatus::Arrived),
    };
    let mut transaction = begin(services).await?;
    let (current, parcels, complete) = expeditions::lock_with_parcels(&mut transaction, membership.organisation_id, id)
        .await
        .map_err(|error| fail!("expeditions.advance.lock", error, %id))?
        .ok_or(ErrorCode::NotFound)?;
    if current != from || !complete || (leaves && parcels.is_empty()) {
        return Err(ErrorCode::Outdated.into());
    }
    // One that got a problem on the way still arrives. Nobody can hand it over.
    if leaves && parcels.iter().any(|parcel| parcel.is_held) {
        return Err(ErrorCode::ParcelHeld.into());
    }
    expeditions::set_status(&mut *transaction, id, to).await.map_err(|error| fail!("expeditions.advance", error, %id))?;
    for parcel in parcels {
        let request_id = parcel.request_id;
        shippings::set_status(&mut transaction, parcel.shipping_id, status, actor_id)
            .await
            .map_err(|error| fail!("expeditions.advance.parcel", error, %request_id))?;
        let product = parcel.product;
        let news = match leaves {
            true => Notification::ParcelShipped { request_id, product },
            false => Notification::ParcelArrived { request_id, product },
        };
        notifications::queue(services, &mut transaction, parcel.customer_id, &news).await?;
    }
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn label(Extension(services): Extension<Services>, Extension(membership): Extension<Membership>, Ids((_, item_id)): Ids<(Uuid, Uuid)>) -> Result<Json<Label>, ApiError> {
    let mut transaction = begin(&services).await?;
    parcels::lock(&mut transaction, &membership, item_id).await?;
    let label = shippings::label(&mut *transaction, membership.organisation_id, item_id)
        .await
        .map_err(|error| fail!("expeditions.label", error, %item_id))?;
    Ok(Json(label.ok_or(ErrorCode::NotFound)?))
}
