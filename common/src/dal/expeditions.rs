//! Flights and vessels. Lock the requests of the parcels first, then the expedition.

use crate::model::access::SiteScope;
use crate::model::enums::{DeliveryMode, ExpeditionStatus, ShippingStatus, TransportMode};
use crate::model::expedition::{Expedition, ExpeditionDetails, ExpeditionParcel};
use crate::model::organisation::Membership;
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

/// `None` if a country is unknown.
pub async fn create(executor: impl PgExecutor<'_>, organisation_id: Uuid, details: &ExpeditionDetails) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "INSERT INTO expeditions (id, organisation_id, mode, origin, destination, reference, departs_at, arrives_at)
         SELECT $1, $2, $3, o.code, d.code, $6, to_timestamp($7::bigint), to_timestamp($8::bigint)
         FROM countries o, countries d WHERE o.code = $4 AND d.code = $5 RETURNING id",
        Uuid::new_v4(),
        organisation_id,
        details.mode as TransportMode,
        details.origin,
        details.destination,
        details.reference.trim(),
        details.departs_at,
        details.arrives_at,
    )
    .fetch_optional(executor)
    .await
}

/// Changes the reference and the planned dates. What it carries depends on the rest. Returns `false` once it left.
pub async fn update(executor: impl PgExecutor<'_>, organisation_id: Uuid, id: Uuid, details: &ExpeditionDetails) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "UPDATE expeditions SET reference = $3, departs_at = to_timestamp($4::bigint), arrives_at = to_timestamp($5::bigint)
         WHERE id = $1 AND organisation_id = $2 AND status = 'planned'",
        id,
        organisation_id,
        details.reference.trim(),
        details.departs_at,
        details.arrives_at,
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Those to come first, or only one of them.
pub async fn of_carrier(executor: impl PgExecutor<'_>, organisation_id: Uuid, id: Option<Uuid>, page: i64, page_size: i64) -> Result<Vec<Expedition>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"SELECT e.id, e.mode AS "mode: TransportMode", e.origin, e.destination, e.reference, e.status AS "status: ExpeditionStatus",
                  extract(epoch FROM e.departs_at)::bigint AS "departs_at!", extract(epoch FROM e.arrives_at)::bigint AS "arrives_at!",
                  extract(epoch FROM e.departed_at)::bigint AS departed_at, extract(epoch FROM e.arrived_at)::bigint AS arrived_at,
                  (SELECT count(*) FROM shippings s WHERE s.expedition_id = e.id) AS "parcels!"
           FROM expeditions e WHERE e.organisation_id = $1 AND ($2::uuid IS NULL OR e.id = $2)
           ORDER BY e.status, e.departs_at DESC, e.id LIMIT $3 OFFSET $4"#,
        organisation_id,
        id,
        page_size,
        page * page_size,
    )
    .fetch_all(executor)
    .await?;
    let expeditions = rows.into_iter().map(|row| Expedition {
        id: row.id,
        details: ExpeditionDetails {
            mode: row.mode,
            origin: row.origin,
            destination: row.destination,
            reference: row.reference,
            departs_at: row.departs_at,
            arrives_at: row.arrives_at,
        },
        status: row.status,
        departed_at: row.departed_at,
        arrived_at: row.arrived_at,
        parcels: row.parcels,
    });
    Ok(expeditions.collect())
}

pub async fn parcels(executor: impl PgExecutor<'_>, id: Uuid) -> Result<Vec<ExpeditionParcel>, sqlx::Error> {
    sqlx::query_as!(
        ExpeditionParcel,
        r#"SELECT i.id AS item_id, r.reference, r.product, r.quantity, i.weight_g, c.name AS city, t.delivery_mode AS "delivery_mode: DeliveryMode",
                  s.status AS "status: Option<ShippingStatus>", h.hold AS "hold: _"
           FROM shippings s JOIN transport_orders t ON t.id = s.transport_order_id JOIN items i ON i.transport_order_id = t.id
           JOIN requests r ON r.id = t.request_id JOIN cities c ON c.id = r.city_id JOIN holds h ON h.request_id = r.id
           WHERE s.expedition_id = $1 ORDER BY r.reference"#,
        id
    )
    .fetch_all(executor)
    .await
}

/// The checked parcels that could travel with it, even those that something holds. Those of the member's
/// sites, the ones that waited longest first. `item_id` asks about only one.
pub async fn candidates(executor: impl PgExecutor<'_>, membership: &Membership, id: Uuid, item_id: Option<Uuid>, limit: i64) -> Result<Vec<ExpeditionParcel>, sqlx::Error> {
    let sites = match &membership.access.sites {
        SiteScope::All => None,
        SiteScope::Only(sites) => Some(sites.as_slice()),
    };
    sqlx::query_as!(
        ExpeditionParcel,
        r#"SELECT i.id AS item_id, r.reference, r.product, r.quantity, i.weight_g, c.name AS city, t.delivery_mode AS "delivery_mode: DeliveryMode",
                  s.status AS "status?: ShippingStatus", h.hold AS "hold: _"
           FROM expeditions e JOIN transport_orders t ON t.organisation_id = e.organisation_id AND t.mode = e.mode
           JOIN items i ON i.transport_order_id = t.id JOIN requests r ON r.id = t.request_id
           JOIN stores w ON w.id = r.store_id AND w.country = e.origin JOIN cities c ON c.id = r.city_id AND c.country = e.destination
           JOIN holds h ON h.request_id = r.id LEFT JOIN shippings s ON s.transport_order_id = t.id
           WHERE e.id = $1 AND e.organisation_id = $2 AND e.status = 'planned' AND r.status = 'ordered' AND i.status = 'received' AND s.expedition_id IS NULL
             AND ($3::uuid[] IS NULL OR i.site_id = ANY ($3)) AND ($4::uuid IS NULL OR i.id = $4)
           ORDER BY i.status_since, i.id LIMIT $5"#,
        id,
        membership.organisation_id,
        sites,
        item_id,
        limit,
    )
    .fetch_all(executor)
    .await
}

/// Locks an expedition until the transaction ends. `None` if it is not this carrier's.
pub async fn lock(executor: impl PgExecutor<'_>, organisation_id: Uuid, id: Uuid) -> Result<Option<ExpeditionStatus>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT status AS "status: ExpeditionStatus" FROM expeditions WHERE id = $1 AND organisation_id = $2 FOR UPDATE"#,
        id,
        organisation_id
    )
    .fetch_optional(executor)
    .await
}

/// A parcel of an expedition, whose request is locked.
pub struct Moved {
    pub shipping_id: Uuid,
    pub request_id: Uuid,
    pub customer_id: Uuid,
    pub product: String,
    pub is_held: bool,
}

/// Locks an expedition with the requests of its parcels, in this order. A parcel that joined meanwhile is
/// in the list without its lock, so the caller must refuse when `complete` is false. A refunded one is not in it.
pub async fn lock_with_parcels(connection: &mut PgConnection, organisation_id: Uuid, id: Uuid) -> Result<Option<(ExpeditionStatus, Vec<Moved>, bool)>, sqlx::Error> {
    let locked = sqlx::query_scalar!(
        "SELECT r.id FROM requests r WHERE r.id IN (
             SELECT t.request_id FROM shippings s JOIN transport_orders t ON t.id = s.transport_order_id JOIN expeditions e ON e.id = s.expedition_id
             WHERE e.id = $1 AND e.organisation_id = $2)
         ORDER BY r.id FOR UPDATE",
        id,
        organisation_id
    )
    .fetch_all(&mut *connection)
    .await?;
    let Some(status) = lock(&mut *connection, organisation_id, id).await? else { return Ok(None) };
    let moved = sqlx::query_as!(
        Moved,
        r#"SELECT s.id AS shipping_id, r.id AS request_id, r.customer_id, r.product, h.hold IS NOT NULL AS "is_held!"
           FROM shippings s JOIN transport_orders t ON t.id = s.transport_order_id JOIN requests r ON r.id = t.request_id JOIN holds h ON h.request_id = r.id
           WHERE s.expedition_id = $1 AND r.status = 'ordered' ORDER BY r.id"#,
        id
    )
    .fetch_all(connection)
    .await?;
    let complete = moved.iter().all(|parcel| locked.contains(&parcel.request_id));
    Ok(Some((status, moved, complete)))
}

/// It departed, or arrived. Call with the expedition locked.
pub async fn set_status(executor: impl PgExecutor<'_>, id: Uuid, status: ExpeditionStatus) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE expeditions SET status = $2, departed_at = coalesce(departed_at, now()), arrived_at = CASE WHEN $2 = 'arrived'::expedition_status THEN now() END WHERE id = $1",
        id,
        status as ExpeditionStatus,
    )
    .execute(executor)
    .await?;
    Ok(())
}
