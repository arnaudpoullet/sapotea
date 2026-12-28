//! What a shopper does once a customer has paid.

use crate::error::{ApiError, Ids, JsonBody};
use crate::handlers::requests::{RUN_BUDGET, begin, commit};
use crate::handlers::testing;
use crate::notifications::{self, Notification};
use crate::services::Services;
use crate::{audit, fail};
use axum::Json;
use axum::extract::Extension;
use axum::http::StatusCode;
use common::dal::audit::NewAuditEntry;
use common::dal::orders::{self, Locked};
use common::dal::payouts;
use common::model::audit::AuditAction;
use common::model::auth::AuthUser;
use common::model::enums::RequestStatus;
use common::model::error::ErrorCode;
use common::model::offer::payout;
use common::model::order::{ItemPrice, Order, Purchase};
use common::model::payment::is_valid_reference;
use common::model::settings::ALL_BPS;
use common::model::tracking::test_number;
use rust_decimal::Decimal;
use sqlx::PgConnection;
use std::time::Instant;
use uuid::Uuid;

pub async fn own(Extension(services): Extension<Services>, Ids(shopper_id): Ids<Uuid>) -> Result<Json<Vec<Order>>, ApiError> {
    let mut transaction = begin(&services).await?;
    let mut own = orders::of_shopper(&mut transaction, shopper_id).await.map_err(|error| fail!("orders.own", error, %shopper_id))?;
    if testing::available(&services).tracking {
        for order in &mut own {
            order.test_number = Some(test_number(&order.reference));
        }
    }
    Ok(Json(own))
}

async fn lock(connection: &mut PgConnection, request_id: Uuid) -> Result<Locked, ApiError> {
    let order = orders::lock(connection, request_id).await.map_err(|error| fail!("orders.lock", error, %request_id))?;
    Ok(order.ok_or(ErrorCode::NotFound)?)
}

/// An order of this shopper, at one of these statuses, whose time is not over.
async fn lock_own(connection: &mut PgConnection, shopper_id: Uuid, request_id: Uuid, statuses: &[RequestStatus]) -> Result<Locked, ApiError> {
    let order = lock(connection, request_id).await?;
    if order.shopper_id != shopper_id {
        return Err(ErrorCode::NotFound.into());
    }
    if order.late || !statuses.contains(&order.status) {
        return Err(ErrorCode::Outdated.into());
    }
    Ok(order)
}

pub async fn confirm(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids((shopper_id, request_id)): Ids<(Uuid, Uuid)>,
    JsonBody(found): JsonBody<ItemPrice>,
) -> Result<StatusCode, ApiError> {
    if !found.is_valid() {
        return Err(ErrorCode::InvalidValue.into());
    }
    let mut transaction = begin(&services).await?;
    let order = lock_own(&mut transaction, shopper_id, request_id, &[RequestStatus::Paid]).await?;
    let advance = payout(order.price, None, order.rates()).advance;
    orders::confirm(&mut transaction, &order, found.price, advance, user.id)
        .await
        .map_err(|error| fail!("orders.confirm", error, %request_id))?;
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn unavailable(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, Ids((shopper_id, request_id)): Ids<(Uuid, Uuid)>) -> Result<StatusCode, ApiError> {
    let mut transaction = begin(&services).await?;
    let order = lock_own(&mut transaction, shopper_id, request_id, &[RequestStatus::Paid, RequestStatus::Confirmed]).await?;
    refund(&services, &mut transaction, &order, Some(user.id)).await?;
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn purchase(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids((shopper_id, request_id)): Ids<(Uuid, Uuid)>,
    JsonBody(Purchase { store_reference }): JsonBody<Purchase>,
) -> Result<StatusCode, ApiError> {
    if !is_valid_reference(&store_reference) {
        return Err(ErrorCode::InvalidValue.into());
    }
    let mut transaction = begin(&services).await?;
    let order = lock_own(&mut transaction, shopper_id, request_id, &[RequestStatus::Confirmed]).await?;
    orders::purchase(&mut transaction, &order, store_reference.trim(), user.id)
        .await
        .map_err(|error| fail!("orders.purchase", error, %request_id))?;
    let notification = Notification::OrderPlaced { request_id, product: order.product };
    notifications::queue(&services, &mut transaction, order.customer_id, &notification).await?;
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Gives the customer everything back, and tells both sides. Call with the order locked, before the
/// shopper has bought anything. `actor_id` is empty when the time was over.
async fn refund(services: &Services, connection: &mut PgConnection, order: &Locked, actor_id: Option<Uuid>) -> Result<(), ApiError> {
    let (request_id, shopper_id) = (order.request_id, order.shopper_id);
    orders::refund(connection, request_id, actor_id).await.map_err(|error| fail!("orders.refund", error, %request_id))?;
    let product = order.product.clone();
    notifications::queue(services, connection, order.customer_id, &Notification::RequestRefunded { request_id, product: product.clone() }).await?;
    notifications::queue_for_shopper(services, connection, shopper_id, &Notification::OrderLost { shopper_id, product }).await
}

/// Refunds what a shopper who cannot work any more has not bought. Call with the shopper locked.
pub async fn refund_unfinished(services: &Services, connection: &mut PgConnection, shopper_id: Uuid, actor_id: Uuid) -> Result<(), ApiError> {
    let unfinished = orders::unfinished(&mut *connection, shopper_id).await.map_err(|error| fail!("orders.unfinished", error, %shopper_id))?;
    for request_id in unfinished {
        let order = lock(connection, request_id).await?;
        refund(services, connection, &order, Some(actor_id)).await?;
    }
    Ok(())
}

/// Refunds every order whose shopper did not buy in time. Safe to run twice at once.
pub async fn refund_late(services: &Services) -> Result<(), ApiError> {
    let start = Instant::now();
    while start.elapsed() < RUN_BUDGET {
        let mut transaction = begin(services).await?;
        let late = orders::next_late(&mut *transaction).await.map_err(|error| fail!("orders.next_late", error))?;
        let Some(request_id) = late else { break };
        let order = lock(&mut transaction, request_id).await?;
        refund(services, &mut transaction, &order, None).await?;
        commit(transaction).await?;
    }
    Ok(())
}

/// An admin saw the item's price in the shop. If the shopper's is close enough, the advance covers the items.
pub async fn verify_price(
    Extension(services): Extension<Services>,
    Extension(admin): Extension<AuthUser>,
    Ids(request_id): Ids<Uuid>,
    JsonBody(seen): JsonBody<ItemPrice>,
) -> Result<StatusCode, ApiError> {
    if !seen.is_valid() {
        return Err(ErrorCode::InvalidValue.into());
    }
    let mut transaction = audit::begin(&services).await?;
    let order = lock(&mut transaction, request_id).await?;
    let item_price = order.item_price.ok_or(ErrorCode::Outdated)?;
    let tolerance = seen.price * Decimal::from(order.price_tolerance_bps) / Decimal::from(ALL_BPS);
    if (item_price - seen.price).abs() > tolerance {
        return Err(ErrorCode::PriceDiffers.into());
    }
    let advance = payout(order.price, Some(item_price * Decimal::from(order.quantity)), order.rates()).advance;
    let changed = payouts::change_advance(&mut *transaction, request_id, advance)
        .await
        .map_err(|error| fail!("orders.verify_price.advance", error, %request_id))?;
    if !changed {
        return Err(ErrorCode::Outdated.into());
    }
    orders::set_verified_price(&mut *transaction, request_id, seen.price)
        .await
        .map_err(|error| fail!("orders.verify_price", error, %request_id))?;
    let entry = NewAuditEntry {
        organisation_id: Some(order.shopper_id),
        detail: &order.reference,
        ..NewAuditEntry::new(admin.id, AuditAction::PriceVerified)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}
