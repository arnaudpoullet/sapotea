//! Parcels on their way from the store. Two orders that a store sent together share a number, and the
//! provider's id.

use crate::model::enums::{InboundStatus, TrackingProvider};
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

/// What the shopper or an admin entered.
pub struct NewTracker<'a> {
    pub url: Option<&'a str>,
    pub number: Option<&'a str>,
    /// Its name. Without it, the provider's likeliest.
    pub carrier: Option<&'a str>,
}

/// Who followed a parcel, to be told to stop.
pub struct Followed {
    pub provider: TrackingProvider,
    pub provider_id: String,
}

fn followed(provider: Option<TrackingProvider>, provider_id: Option<String>) -> Option<Followed> {
    provider.zip(provider_id).map(|(provider, provider_id)| Followed { provider, provider_id })
}

/// Replaces an item's tracker, and returns who followed the old one. Saving the same number and carrier
/// again keeps it followed. Call with the item locked.
pub async fn save(connection: &mut PgConnection, item_id: Uuid, new: &NewTracker<'_>) -> Result<Option<Followed>, sqlx::Error> {
    let same = sqlx::query!(
        "UPDATE trackers SET url = $2 WHERE item_id = $1 AND number IS NOT DISTINCT FROM $3 AND carrier IS NOT DISTINCT FROM $4 AND NOT stopped",
        item_id,
        new.url,
        new.number,
        new.carrier,
    )
    .execute(&mut *connection)
    .await?;
    if same.rows_affected() == 1 {
        return Ok(None);
    }
    let old = sqlx::query!(r#"DELETE FROM trackers WHERE item_id = $1 RETURNING provider AS "provider: TrackingProvider", provider_id"#, item_id)
        .fetch_optional(&mut *connection)
        .await?;
    sqlx::query!(
        "INSERT INTO trackers (id, item_id, url, number, carrier) VALUES ($1, $2, $3, $4, $5)",
        Uuid::new_v4(),
        item_id,
        new.url,
        new.number,
        new.carrier,
    )
    .execute(connection)
    .await?;
    Ok(old.and_then(|old| followed(old.provider, old.provider_id)))
}

/// Whether someone entered where the parcel is. Call with the item locked.
pub async fn exists(executor: impl PgExecutor<'_>, item_id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(r#"SELECT EXISTS (SELECT 1 FROM trackers WHERE item_id = $1) AS "exists!""#, item_id)
        .fetch_one(executor)
        .await
}

/// Nobody follows it any more. Returns `None` without a tracker.
pub async fn stop(connection: &mut PgConnection, item_id: Uuid) -> Result<Option<Option<Followed>>, sqlx::Error> {
    let old = sqlx::query!(r#"SELECT provider AS "provider: TrackingProvider", provider_id FROM trackers WHERE item_id = $1 FOR UPDATE"#, item_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(old) = old else { return Ok(None) };
    sqlx::query!("UPDATE trackers SET stopped = true, provider = NULL, provider_id = NULL WHERE item_id = $1", item_id)
        .execute(connection)
        .await?;
    Ok(Some(followed(old.provider, old.provider_id)))
}

/// Who follows the parcel of a request, if anyone does.
pub async fn of_request(executor: impl PgExecutor<'_>, request_id: Uuid) -> Result<Option<Followed>, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT k.provider AS "provider: TrackingProvider", k.provider_id
           FROM trackers k JOIN items i ON i.id = k.item_id JOIN transport_orders t ON t.id = i.transport_order_id
           WHERE t.request_id = $1 ORDER BY i.created_at, i.id LIMIT 1"#,
        request_id
    )
    .fetch_optional(executor)
    .await?;
    Ok(row.and_then(|row| followed(row.provider, row.provider_id)))
}

/// Whether another parcel needs it.
pub async fn is_followed(executor: impl PgExecutor<'_>, provider: TrackingProvider, provider_id: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM trackers WHERE provider = $1 AND provider_id = $2) AS "followed!""#,
        provider as TrackingProvider,
        provider_id
    )
    .fetch_one(executor)
    .await
}

/// A number that nobody follows yet.
pub struct Unregistered {
    pub id: Uuid,
    pub url: Option<String>,
    pub number: String,
    pub carrier: Option<String>,
}

pub async fn unregistered_of(executor: impl PgExecutor<'_>, item_id: Uuid) -> Result<Option<Unregistered>, sqlx::Error> {
    sqlx::query_as!(
        Unregistered,
        r#"SELECT id, url, number AS "number!", carrier FROM trackers WHERE item_id = $1 AND provider IS NULL AND number IS NOT NULL AND NOT stopped"#,
        item_id
    )
    .fetch_optional(executor)
    .await
}

/// For parcels that the carrier still waits for, those that waited longest first.
pub async fn unregistered(executor: impl PgExecutor<'_>, limit: i64) -> Result<Vec<Unregistered>, sqlx::Error> {
    sqlx::query_as!(
        Unregistered,
        r#"SELECT k.id, k.url, k.number AS "number!", k.carrier FROM trackers k JOIN items i ON i.id = k.item_id
           WHERE k.provider IS NULL AND k.number IS NOT NULL AND NOT k.stopped AND i.status < 'received'
           ORDER BY k.checked_at NULLS FIRST, k.id LIMIT $1"#,
        limit
    )
    .fetch_all(executor)
    .await
}

/// The provider accepted the number. Returns `false` if the tracker was replaced or stopped meanwhile.
pub async fn set_registered(executor: impl PgExecutor<'_>, id: Uuid, provider: TrackingProvider, provider_id: &str) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "UPDATE trackers SET provider = $2, provider_id = $3, checked_at = now() WHERE id = $1 AND provider IS NULL AND NOT stopped",
        id,
        provider as TrackingProvider,
        provider_id,
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Not registered this time. `stopped` when asking again is useless.
pub async fn set_unregistered(executor: impl PgExecutor<'_>, id: Uuid, stopped: bool) -> Result<(), sqlx::Error> {
    sqlx::query!("UPDATE trackers SET checked_at = now(), stopped = stopped OR $2 WHERE id = $1 AND provider IS NULL", id, stopped)
        .execute(executor)
        .await?;
    Ok(())
}

/// The number behind a provider's id, if a parcel of ours has it.
pub async fn number_of(executor: impl PgExecutor<'_>, provider: TrackingProvider, provider_id: &str) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT number AS "number!" FROM trackers WHERE provider = $1 AND provider_id = $2 LIMIT 1"#,
        provider as TrackingProvider,
        provider_id
    )
    .fetch_optional(executor)
    .await
}

/// Numbers without news for a day, whose parcels the carrier still waits for.
pub async fn due(executor: impl PgExecutor<'_>, provider: TrackingProvider, limit: i64) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT k.number AS "number!" FROM trackers k JOIN items i ON i.id = k.item_id
           WHERE k.provider = $1 AND k.status <> 'delivered' AND i.status < 'received' AND k.checked_at <= now() - interval '1 day'
           GROUP BY k.number ORDER BY min(k.checked_at), k.number LIMIT $2"#,
        provider as TrackingProvider,
        limit
    )
    .fetch_all(executor)
    .await
}

pub async fn set_checked(executor: impl PgExecutor<'_>, provider: TrackingProvider, numbers: &[String]) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE trackers SET checked_at = now() WHERE provider = $1 AND number = ANY ($2)",
        provider as TrackingProvider,
        numbers
    )
    .execute(executor)
    .await?;
    Ok(())
}

/// The items that a provider's id is about.
pub async fn items(executor: impl PgExecutor<'_>, provider: TrackingProvider, provider_id: &str) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT item_id FROM trackers WHERE provider = $1 AND provider_id = $2 ORDER BY item_id",
        provider as TrackingProvider,
        provider_id
    )
    .fetch_all(executor)
    .await
}

/// Returns `false` if the item is no longer followed by this id. A delivered parcel stays delivered.
/// Call with the item locked.
pub async fn set_status(executor: impl PgExecutor<'_>, item_id: Uuid, provider: TrackingProvider, provider_id: &str, status: InboundStatus) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "UPDATE trackers SET status = CASE WHEN status = 'delivered' THEN status ELSE $4 END, checked_at = now()
         WHERE item_id = $1 AND provider = $2 AND provider_id = $3",
        item_id,
        provider as TrackingProvider,
        provider_id,
        status as InboundStatus,
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}
