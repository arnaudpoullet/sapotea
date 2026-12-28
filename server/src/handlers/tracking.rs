//! Follows parcels from the store to the carrier. The provider is never called while a lock is held.

use crate::auth::token::now_secs;
use crate::error::{ApiError, Ids, JsonBody};
use crate::handlers::requests::{RUN_BUDGET, begin, commit};
use crate::services::Services;
use crate::tracking::{Found, MAX_NUMBERS, Tracking, TrackingError, WebhookError};
use crate::{audit, fail, ratelimit};
use axum::body::Bytes;
use axum::extract::Extension;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{post, put};
use axum::{Json, Router};
use common::dal::audit::NewAuditEntry;
use common::dal::orders::{self, Locked};
use common::dal::parcels;
use common::dal::trackers::{self, Followed, NewTracker, Unregistered};
use common::model::audit::AuditAction;
use common::model::auth::AuthUser;
use common::model::enums::{InboundStatus, ParcelStatus, RequestStatus, TrackingProvider};
use common::model::error::ErrorCode;
use common::model::store::link_host;
use common::model::tracking::{TrackingLink, TrackingOverride, clean_carrier, clean_number};
use common::routes::{PATH_REQUEST_TRACKING, PATH_TRACKING_CARRIERS};
use sqlx::PgConnection;
use std::time::Instant;
use strum::IntoEnumIterator;
use uuid::Uuid;

/// In one run. The next one continues.
const MAX_REGISTRATIONS: i64 = 100;

pub fn admin_tracking_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route(PATH_REQUEST_TRACKING, put(correct).delete(stop)).route(PATH_TRACKING_CARRIERS, post(carriers))
}

fn checked_link(link: &str) -> Result<&str, ApiError> {
    let link = link.trim();
    if link_host(link).is_some() { Ok(link) } else { Err(ErrorCode::InvalidUrl.into()) }
}

/// Empty is no number. Anything else must look like one.
fn checked_number(number: Option<&str>) -> Result<Option<String>, ApiError> {
    match number.map(str::trim).filter(|number| !number.is_empty()) {
        Some(number) => Ok(Some(clean_number(number).ok_or(ErrorCode::InvalidValue)?)),
        None => Ok(None),
    }
}

async fn lock_order(connection: &mut PgConnection, request_id: Uuid) -> Result<Locked, ApiError> {
    let order = orders::lock(connection, request_id).await.map_err(|error| fail!("tracking.order", error, %request_id))?;
    Ok(order.ok_or(ErrorCode::NotFound)?)
}

/// The order's item, until the carrier has accepted it. Before that, a store may still send another parcel.
async fn lock_item(connection: &mut PgConnection, request_id: Uuid) -> Result<Uuid, ApiError> {
    let item_id = parcels::item_of(&mut *connection, request_id)
        .await
        .map_err(|error| fail!("tracking.item", error, %request_id))?
        .ok_or(ErrorCode::Outdated)?;
    let item = parcels::lock(connection, item_id).await.map_err(|error| fail!("tracking.lock", error, %item_id))?;
    let item = item.ok_or(ErrorCode::NotFound)?;
    if item.status == ParcelStatus::Received { Err(ErrorCode::Outdated.into()) } else { Ok(item_id) }
}

async fn save(connection: &mut PgConnection, item_id: Uuid, new: &NewTracker<'_>, actor_id: Uuid) -> Result<Option<Followed>, ApiError> {
    let old = trackers::save(connection, item_id, new).await.map_err(|error| fail!("tracking.save", error, %item_id))?;
    parcels::advance(connection, item_id, ParcelStatus::AwaitingReception, None, Some(actor_id))
        .await
        .map_err(|error| fail!("tracking.sent", error, %item_id))?;
    Ok(old)
}

/// The store has sent the parcel. The shopper says so once: an admin corrects it.
pub async fn set_link(
    Extension(services): Extension<Services>,
    Extension(user): Extension<AuthUser>,
    Ids((shopper_id, request_id)): Ids<(Uuid, Uuid)>,
    JsonBody(link): JsonBody<TrackingLink>,
) -> Result<StatusCode, ApiError> {
    let number = checked_number(link.number.as_deref())?;
    let new = NewTracker {
        url: Some(checked_link(&link.url)?),
        number: number.as_deref(),
        carrier: Some(clean_carrier(&link.carrier).ok_or(ErrorCode::InvalidValue)?),
    };
    let mut transaction = begin(&services).await?;
    let order = lock_order(&mut transaction, request_id).await?;
    if order.shopper_id != shopper_id {
        return Err(ErrorCode::NotFound.into());
    }
    if order.status != RequestStatus::Ordered {
        return Err(ErrorCode::Outdated.into());
    }
    let item_id = lock_item(&mut transaction, request_id).await?;
    let is_set = trackers::exists(&mut *transaction, item_id).await.map_err(|error| fail!("tracking.exists", error, %item_id))?;
    if is_set {
        return Err(ErrorCode::Outdated.into());
    }
    let old = save(&mut transaction, item_id, &new, user.id).await?;
    commit(transaction).await?;
    follow(&services, item_id, old).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn correct(
    Extension(services): Extension<Services>,
    Extension(admin): Extension<AuthUser>,
    Ids(request_id): Ids<Uuid>,
    JsonBody(correction): JsonBody<TrackingOverride>,
) -> Result<StatusCode, ApiError> {
    let number = checked_number(correction.number.as_deref())?;
    let new = NewTracker {
        url: correction.url.as_deref().map(checked_link).transpose()?,
        number: number.as_deref(),
        carrier: correction.carrier.as_deref().map(|name| clean_carrier(name).ok_or(ErrorCode::InvalidValue)).transpose()?,
    };
    if new.url.is_none() && new.number.is_none() {
        return Err(ErrorCode::InvalidValue.into());
    }
    let mut transaction = audit::begin(&services).await?;
    let order = lock_order(&mut transaction, request_id).await?;
    let item_id = lock_item(&mut transaction, request_id).await?;
    let old = save(&mut transaction, item_id, &new, admin.id).await?;
    audit::commit(transaction, &entry(&order, admin.id, AuditAction::TrackingChanged)).await?;
    follow(&services, item_id, old).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn stop(Extension(services): Extension<Services>, Extension(admin): Extension<AuthUser>, Ids(request_id): Ids<Uuid>) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    let order = lock_order(&mut transaction, request_id).await?;
    let item_id = lock_item(&mut transaction, request_id).await?;
    let old = trackers::stop(&mut transaction, item_id)
        .await
        .map_err(|error| fail!("tracking.stop", error, %item_id))?
        .ok_or(ErrorCode::Outdated)?;
    audit::commit(transaction, &entry(&order, admin.id, AuditAction::TrackingStopped)).await?;
    if let Some(old) = old {
        forget(&services, &old).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

fn entry(order: &Locked, admin_id: Uuid, action: AuditAction) -> NewAuditEntry<'_> {
    NewAuditEntry {
        organisation_id: Some(order.shopper_id),
        detail: &order.reference,
        ..NewAuditEntry::new(admin_id, action)
    }
}

/// `carriers`, for a shopper.
pub async fn suggest(Extension(services): Extension<Services>, Ids(shopper_id): Ids<Uuid>, number: JsonBody<String>) -> Result<Json<Vec<String>>, ApiError> {
    ratelimit::check_tracking_carriers(&services, shopper_id).await?;
    carriers(Extension(services), number).await
}

/// The delivery companies that may carry this number, the likeliest first.
async fn carriers(Extension(services): Extension<Services>, JsonBody(number): JsonBody<String>) -> Result<Json<Vec<String>>, ApiError> {
    let number = checked_number(Some(&number))?.ok_or(ErrorCode::InvalidValue)?;
    let Some(tracking) = services.tracking.as_deref() else {
        return Ok(Json(Vec::new()));
    };
    // The provider's file has logged why.
    Ok(Json(tracking.carriers(&number).await.unwrap_or_default()))
}

/// Has a new number followed at once, if there is one, and the old one forgotten.
async fn follow(services: &Services, item_id: Uuid, old: Option<Followed>) -> Result<(), ApiError> {
    let new = trackers::unregistered_of(&services.pool, item_id).await.map_err(|error| fail!("tracking.follow", error, %item_id))?;
    if let Some((tracking, new)) = services.tracking.as_deref().zip(new) {
        register(services, tracking, &new).await?;
    }
    // Afterwards, because it can be the same number.
    match old {
        Some(old) => forget(services, &old).await,
        None => Ok(()),
    }
}

/// The scheduled task tries again when the provider does not answer.
async fn register(services: &Services, tracking: &Tracking, new: &Unregistered) -> Result<(), ApiError> {
    let tracker_id = new.id;
    let provider = tracking.provider_for(&new.number);
    let found = match tracking.register(&new.number, new.url.as_deref(), new.carrier.as_deref()).await {
        Ok(found) => found,
        Err(error) => {
            return trackers::set_unregistered(&services.pool, tracker_id, error == TrackingError::NotTrackable)
                .await
                .map_err(|error| fail!("tracking.set_unregistered", error, %tracker_id));
        }
    };
    let kept = trackers::set_registered(&services.pool, tracker_id, provider, &found.provider_id)
        .await
        .map_err(|error| fail!("tracking.set_registered", error, %tracker_id))?;
    if kept {
        apply(services, provider, &found).await
    } else {
        let Found { provider_id, .. } = found;
        forget(services, &Followed { provider, provider_id }).await
    }
}

/// Tells the provider to stop, unless another parcel has the same number.
async fn forget(services: &Services, old: &Followed) -> Result<(), ApiError> {
    let is_followed = trackers::is_followed(&services.pool, old.provider, &old.provider_id)
        .await
        .map_err(|error| fail!("tracking.is_followed", error))?;
    if let (false, Some(tracking)) = (is_followed, services.tracking.as_deref()) {
        // A parcel followed for nothing harms nobody.
        let _ = tracking.stop(old.provider, &old.provider_id).await;
    }
    Ok(())
}

/// Stores news about a parcel. Repeating it changes nothing.
pub async fn apply(services: &Services, provider: TrackingProvider, found: &Found) -> Result<(), ApiError> {
    let items = trackers::items(&services.pool, provider, &found.provider_id).await.map_err(|error| fail!("tracking.items", error))?;
    for item_id in items {
        let mut transaction = begin(services).await?;
        parcels::lock(&mut transaction, item_id).await.map_err(|error| fail!("tracking.apply.lock", error, %item_id))?;
        let is_followed = trackers::set_status(&mut *transaction, item_id, provider, &found.provider_id, found.status)
            .await
            .map_err(|error| fail!("tracking.apply", error, %item_id))?;
        if is_followed && found.status == InboundStatus::Delivered {
            parcels::advance(&mut transaction, item_id, ParcelStatus::DeliveredToWarehouse, None, None)
                .await
                .map_err(|error| fail!("tracking.apply.delivered", error, %item_id))?;
        }
        commit(transaction).await?;
    }
    Ok(())
}

/// A provider has news. An error makes it try again, so only a failure of ours, or of its API, is one.
pub async fn receive(Extension(services): Extension<Services>, Ids(provider): Ids<TrackingProvider>, headers: HeaderMap, body: Bytes) -> Result<StatusCode, ApiError> {
    let tracking = services.tracking.as_deref().ok_or(ErrorCode::NotFound)?;
    let now = i64::try_from(now_secs()).unwrap_or(i64::MAX);
    let provider_id = match tracking.read_webhook(provider, &headers, &body, now) {
        Ok(provider_id) => provider_id,
        Err(WebhookError::Forged) => return Err(ErrorCode::Unauthorized.into()),
        Err(WebhookError::Unreadable) => {
            tracing::error!(action = "tracking.receive", provider = provider.as_ref(), "cannot read a provider's notification");
            return Ok(StatusCode::OK);
        }
    };
    // Postgres refuses this character with an error.
    if provider_id.contains('\0') {
        return Ok(StatusCode::OK);
    }
    let number = trackers::number_of(&services.pool, provider, &provider_id).await.map_err(|error| fail!("tracking.receive", error))?;
    let Some(number) = number else { return Ok(StatusCode::OK) };
    // The provider's file has logged why.
    let found = tracking.fetch(provider, &[number]).await.map_err(|_| ErrorCode::Internal)?;
    if let Some(found) = found.iter().find(|found| found.provider_id == provider_id) {
        apply(&services, provider, found).await?;
    }
    Ok(StatusCode::OK)
}

/// Registers the numbers that a provider could not take before, then asks for news of those that had
/// none for a day, in case a webhook was lost. Safe to run twice at once.
pub async fn update_due(services: &Services) -> Result<(), ApiError> {
    let Some(tracking) = services.tracking.as_deref() else { return Ok(()) };
    let start = Instant::now();
    let waiting = trackers::unregistered(&services.pool, MAX_REGISTRATIONS).await.map_err(|error| fail!("tracking.unregistered", error))?;
    for new in &waiting {
        if start.elapsed() >= RUN_BUDGET {
            return Ok(());
        }
        // Already logged. One failure must not stop the others.
        let _ = register(services, tracking, new).await;
    }
    for provider in TrackingProvider::iter() {
        while start.elapsed() < RUN_BUDGET {
            let numbers = trackers::due(&services.pool, provider, MAX_NUMBERS as i64).await.map_err(|error| fail!("tracking.due", error))?;
            if numbers.is_empty() {
                break;
            }
            // Not configured, or it does not answer. The next run tries again.
            let Ok(found) = tracking.fetch(provider, &numbers).await else { break };
            trackers::set_checked(&services.pool, provider, &numbers).await.map_err(|error| fail!("tracking.checked", error))?;
            for found in &found {
                let _ = apply(services, provider, found).await;
            }
        }
    }
    Ok(())
}
