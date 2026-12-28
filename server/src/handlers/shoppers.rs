use crate::auth::middleware::require_shopper;
use crate::error::{ApiError, Ids, JsonBody, Params};
use crate::handlers::requests::{begin, commit};
use crate::handlers::{offers, orders, tracking};
use crate::notifications::{self, Notification};
use crate::services::Services;
use crate::{audit, fail};
use axum::extract::Extension;
use axum::http::StatusCode;
use axum::middleware::from_fn;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use common::dal::audit::NewAuditEntry;
use common::dal::offers::Lost;
use common::dal::requests::{self, OpenFilter};
use common::dal::{self, payments, shoppers, users};
use common::model::audit::AuditAction;
use common::model::auth::AuthUser;
use common::model::enums::ShopperStatus;
use common::model::error::ErrorCode;
use common::model::places::is_country_code;
use common::model::request::OpenRequest;
use common::model::shopper::{Shopper, ShopperApplication, ShopperDecision, Suspension};
use common::routes::{
    PATH_ORDER_CONFIRMATION, PATH_ORDER_PURCHASE, PATH_ORDER_TRACKING, PATH_ORDER_UNAVAILABILITY, PATH_ORDERS, PATH_OWN_OFFER, PATH_OWN_OFFERS, PATH_REQUEST_OFFERS, PATH_REQUESTS,
    PATH_SHOPPER_APPLICATION, PATH_SHOPPER_STATUS, PATH_SHOPPER_TERMS, PATH_SHOPPERS, PATH_SUSPENSION, PATH_TRACKING_CARRIERS,
};
use serde::Deserialize;
use sqlx::PgConnection;
use uuid::Uuid;

/// Behind `require_user`.
pub fn application_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route(PATH_SHOPPER_APPLICATION, post(apply))
}

/// Nested in an organisation, behind `require_member`.
pub fn shopper_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route(PATH_REQUESTS, get(open_requests))
        .route(PATH_REQUEST_OFFERS, post(offers::create))
        .route(PATH_SHOPPER_TERMS, get(offers::terms))
        .route(PATH_OWN_OFFERS, get(offers::own))
        .route(PATH_OWN_OFFER, delete(offers::withdraw))
        .route(PATH_ORDERS, get(orders::own))
        .route(PATH_ORDER_CONFIRMATION, post(orders::confirm))
        .route(PATH_ORDER_UNAVAILABILITY, post(orders::unavailable))
        .route(PATH_ORDER_PURCHASE, post(orders::purchase))
        .route(PATH_ORDER_TRACKING, put(tracking::set_link))
        .route(PATH_TRACKING_CARRIERS, post(tracking::suggest))
        .layer(from_fn(require_shopper))
}

pub fn admin_shopper_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route(PATH_SHOPPERS, get(all))
        .route(PATH_SHOPPER_STATUS, put(decide))
        .route(PATH_SUSPENSION, put(set_suspended))
}

async fn apply(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, JsonBody(application): JsonBody<ShopperApplication>) -> Result<StatusCode, ApiError> {
    if user.phone.is_none() {
        return Err(ErrorCode::PhoneRequired.into());
    }
    let is_known = application.is_valid()
        && shoppers::is_origin(&services.pool, &application.country)
            .await
            .map_err(|error| fail!("shoppers.apply.country", error))?;
    if !is_known {
        return Err(ErrorCode::InvalidValue.into());
    }
    let mut transaction = begin(&services).await?;
    let applied = shoppers::apply(&mut transaction, user.id, &application).await.map_err(|error| fail!("shoppers.apply", error))?;
    if !applied {
        return Err(ErrorCode::Forbidden.into());
    }
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn all(Extension(services): Extension<Services>) -> Result<Json<Vec<Shopper>>, ApiError> {
    let mut transaction = begin(&services).await?;
    let shoppers = shoppers::all(&mut transaction).await.map_err(|error| fail!("shoppers.all", error))?;
    Ok(Json(shoppers))
}

async fn decide(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids(shopper_id): Ids<Uuid>,
    JsonBody(ShopperDecision { status, application }): JsonBody<ShopperDecision>,
) -> Result<StatusCode, ApiError> {
    let (action, notification) = match status {
        ShopperStatus::Approved => (AuditAction::ShopperApproved, Notification::ShopperApproved { organisation_id: shopper_id }),
        ShopperStatus::Rejected => (AuditAction::ShopperRejected, Notification::ShopperRejected),
        ShopperStatus::Suspended => (AuditAction::ShopperSuspended, Notification::ShopperSuspended),
        ShopperStatus::Pending => return Err(ErrorCode::InvalidValue.into()),
    };
    let mut transaction = audit::begin(&services).await?;
    let current = shoppers::status(&mut *transaction, shopper_id)
        .await
        .map_err(|error| fail!("shoppers.decide.status", error, %shopper_id))?
        .ok_or(ErrorCode::NotFound)?;
    let changed = current.can_become(status)
        && shoppers::set_status(&mut *transaction, shopper_id, current, status, &application)
            .await
            .map_err(|error| fail!("shoppers.decide", error, %shopper_id))?;
    if !changed {
        return Err(ErrorCode::Outdated.into());
    }
    let owner = shoppers::active_owner(&mut *transaction, shopper_id)
        .await
        .map_err(|error| fail!("shoppers.decide.owner", error, %shopper_id))?;
    if let Some(owner) = owner {
        notifications::queue(&services, &mut transaction, owner, &notification).await?;
    }
    if status == ShopperStatus::Suspended {
        withdraw_all(&services, &mut transaction, shopper_id, user.id).await?;
    }
    let entry = NewAuditEntry {
        organisation_id: Some(shopper_id),
        ..NewAuditEntry::new(user.id, action)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Locks one person out, or lets them back in. The offers of their shopper organisation stay while
/// someone else can handle them. As a customer, what they have not paid yet is cancelled.
async fn set_suspended(
    Extension(services): Extension<Services>,
    Extension(admin): Extension<AuthUser>,
    Ids(user_id): Ids<Uuid>,
    JsonBody(Suspension { suspended }): JsonBody<Suspension>,
) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    let standing = users::lock_standing(&mut *transaction, user_id)
        .await
        .map_err(|error| fail!("shoppers.set_suspended.standing", error, %user_id))?
        .ok_or(ErrorCode::NotFound)?;
    if standing.admin {
        return Err(ErrorCode::Forbidden.into());
    }
    if standing.suspended == suspended {
        return Err(ErrorCode::Outdated.into());
    }
    let shopper_ids = shoppers::lock_of_member(&mut *transaction, user_id)
        .await
        .map_err(|error| fail!("shoppers.set_suspended.lock", error, %user_id))?;
    users::set_suspended(&mut *transaction, user_id, suspended)
        .await
        .map_err(|error| fail!("shoppers.set_suspended", error, %user_id))?;
    for shopper_id in shopper_ids {
        close_if_deserted(&services, &mut transaction, shopper_id, admin.id).await?;
    }
    if suspended {
        payments::cancel_of_customer(&mut transaction, user_id)
            .await
            .map_err(|error| fail!("shoppers.set_suspended.payments", error, %user_id))?;
    }
    let action = if suspended { AuditAction::AccountSuspended } else { AuditAction::AccountRestored };
    let entry = NewAuditEntry {
        subject_id: Some(user_id),
        ..NewAuditEntry::new(admin.id, action)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Call before a change that may leave the shopper without an active member, and `close_if_deserted`
/// after it. Returns `false` for a carrier.
pub async fn lock(connection: &mut PgConnection, organisation_id: Uuid) -> Result<bool, ApiError> {
    shoppers::lock(connection, organisation_id).await.map_err(|error| fail!("shoppers.lock", error, %organisation_id))
}

/// Withdraws the offers of a shopper that has no active member left.
pub async fn close_if_deserted(services: &Services, connection: &mut PgConnection, shopper_id: Uuid, actor_id: Uuid) -> Result<(), ApiError> {
    let active = shoppers::active_members(&mut *connection, shopper_id)
        .await
        .map_err(|error| fail!("shoppers.close_if_deserted", error, %shopper_id))?;
    if active.is_empty() {
        withdraw_all(services, connection, shopper_id, actor_id).await
    } else {
        Ok(())
    }
}

/// Nobody waits for a shopper who cannot work any more. Customers who paid get everything back, unless
/// the goods are bought. Those whose payment was being checked are told.
async fn withdraw_all(services: &Services, connection: &mut PgConnection, shopper_id: Uuid, actor_id: Uuid) -> Result<(), ApiError> {
    orders::refund_unfinished(services, connection, shopper_id, actor_id).await?;
    let lost = dal::offers::withdraw_all(connection, shopper_id)
        .await
        .map_err(|error| fail!("shoppers.withdraw_all", error, %shopper_id))?;
    for Lost { request_id, customer_id, product } in lost {
        notifications::queue(services, connection, customer_id, &Notification::OfferLost { request_id, product }).await?;
    }
    Ok(())
}

#[derive(Deserialize)]
struct Filter {
    store_id: Option<Uuid>,
    country: Option<String>,
}

async fn open_requests(Extension(services): Extension<Services>, Ids(organisation_id): Ids<Uuid>, Params(Filter { store_id, country }): Params<Filter>) -> Result<Json<Vec<OpenRequest>>, ApiError> {
    if country.as_deref().is_some_and(|code| !is_country_code(code)) {
        return Err(ErrorCode::InvalidValue.into());
    }
    let open = requests::open(&services.pool, organisation_id, &OpenFilter { store_id, country })
        .await
        .map_err(|error| fail!("shoppers.open_requests", error))?;
    Ok(Json(open))
}
