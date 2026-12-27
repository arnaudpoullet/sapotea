use crate::auth::middleware::require_permission;
use crate::error::{ApiError, Ids, JsonBody};
use crate::services::Services;
use crate::{audit, fail};
use axum::extract::Extension;
use axum::http::StatusCode;
use axum::middleware::from_fn_with_state;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use common::dal::audit::NewAuditEntry;
use common::dal::carriers;
use common::model::access::Permission;
use common::model::audit::AuditAction;
use common::model::auth::AuthUser;
use common::model::carrier::{CarrierStatus, DeliveryZone};
use common::model::enums::DeliveryMode;
use common::model::error::ErrorCode;
use common::routes::{PATH_CARRIER_STATUS, PATH_DELIVERY_ZONE, PATH_DELIVERY_ZONES};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

/// Nested in an organisation, behind `require_member`.
pub fn zone_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    let view = Router::new()
        .route(PATH_DELIVERY_ZONES, get(zones))
        .layer(from_fn_with_state(Permission::ZonesView, require_permission));
    let manage = Router::new()
        .route(PATH_DELIVERY_ZONES, post(save_zone))
        .route(PATH_DELIVERY_ZONE, delete(remove_zone))
        .layer(from_fn_with_state(Permission::ZonesManage, require_permission));
    view.merge(manage)
}

pub fn admin_carrier_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route(PATH_CARRIER_STATUS, put(set_status))
}

async fn zones(Extension(services): Extension<Services>, Ids(organisation_id): Ids<Uuid>) -> Result<Json<Vec<DeliveryZone>>, ApiError> {
    let zones = carriers::zones(&services.pool, organisation_id)
        .await
        .map_err(|error| fail!("carriers.zones", error, %organisation_id))?;
    Ok(Json(zones))
}

async fn commit_zone(transaction: Transaction<'static, Postgres>, user: &AuthUser, organisation_id: Uuid, mode: DeliveryMode, city: &str, change: &str) -> Result<StatusCode, ApiError> {
    let entry = NewAuditEntry {
        organisation_id: Some(organisation_id),
        detail: &format!("{city}, {}: {change}", mode.as_ref()),
        ..NewAuditEntry::new(user.id, AuditAction::ZonesChanged)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// One zone at a time, so that two managers cannot undo each other's work.
async fn save_zone(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids(organisation_id): Ids<Uuid>,
    JsonBody(zone): JsonBody<DeliveryZone>,
) -> Result<StatusCode, ApiError> {
    if !zone.is_valid() {
        return Err(ErrorCode::InvalidValue.into());
    }
    let mut transaction = audit::begin(&services).await?;
    let city = carriers::save_zone(&mut *transaction, organisation_id, &zone)
        .await
        .map_err(|error| fail!("carriers.save_zone", error, %organisation_id))?
        .ok_or(ErrorCode::InvalidValue)?;
    let change = format!("{} - {} days", zone.lead_days_min, zone.lead_days_max);
    commit_zone(transaction, &user, organisation_id, zone.mode, &city, &change).await
}

async fn remove_zone(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids((organisation_id, city_id, mode)): Ids<(Uuid, Uuid, DeliveryMode)>,
) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    let city = carriers::remove_zone(&mut *transaction, organisation_id, city_id, mode)
        .await
        .map_err(|error| fail!("carriers.remove_zone", error, %organisation_id))?
        .ok_or(ErrorCode::NotFound)?;
    commit_zone(transaction, &user, organisation_id, mode, &city, "removed").await
}

async fn set_status(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids(organisation_id): Ids<Uuid>,
    JsonBody(request): JsonBody<CarrierStatus>,
) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    let changed = carriers::set_status(&mut *transaction, organisation_id, request)
        .await
        .map_err(|error| fail!("carriers.set_status", error, %organisation_id))?;
    if !changed {
        return Err(ErrorCode::NotFound.into());
    }
    let CarrierStatus { active, preferred } = request;
    let entry = NewAuditEntry {
        organisation_id: Some(organisation_id),
        detail: &format!("active: {active}, preferred: {preferred}"),
        ..NewAuditEntry::new(user.id, AuditAction::CarrierStatusChanged)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}
