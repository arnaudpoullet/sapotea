//! Checked parcels, up to the customer. Every change locks the request first, which is enough to
//! serialise what happens to its parcel.

use crate::model::access::SiteScope;
use crate::model::enums::{AttemptReason, DeliveryMode, ExpeditionStatus, OrganisationRole, RequestStatus, ShippingStatus, TransportMode};
use crate::model::phone::Phone;
use crate::model::request::{Address, Position};
use crate::model::shipping::{AdminShipping, Courier, Delivery, FailedAttempt, Hold, Home, Label, ShippingEvent};
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

/// Puts a parcel in an expedition, and creates what travels if it is the first time. Call with the
/// request locked, then the expedition.
pub async fn join(connection: &mut PgConnection, item_id: Uuid, expedition_id: Uuid, actor_id: Uuid) -> Result<(), sqlx::Error> {
    let known = sqlx::query_scalar!(
        "UPDATE shippings s SET expedition_id = $2 FROM items i WHERE i.id = $1 AND s.transport_order_id = i.transport_order_id RETURNING s.id",
        item_id,
        expedition_id
    )
    .fetch_optional(&mut *connection)
    .await?;
    if known.is_some() {
        return Ok(());
    }
    let (id, container_id) = (Uuid::new_v4(), Uuid::new_v4());
    sqlx::query!(
        "INSERT INTO shippings (id, transport_order_id, expedition_id, code_digits) SELECT $1, i.transport_order_id, $3, s.delivery_code_digits FROM items i, settings s WHERE i.id = $2",
        id,
        item_id,
        expedition_id,
    )
    .execute(&mut *connection)
    .await?;
    sqlx::query!(
        "INSERT INTO containers (id, shipping_id, barcode)
         SELECT $1, $2, r.reference FROM items i JOIN transport_orders t ON t.id = i.transport_order_id JOIN requests r ON r.id = t.request_id WHERE i.id = $3",
        container_id,
        id,
        item_id,
    )
    .execute(&mut *connection)
    .await?;
    sqlx::query!("UPDATE items SET container_id = $2 WHERE id = $1", item_id, container_id)
        .execute(&mut *connection)
        .await?;
    record(connection, id, Some(actor_id)).await
}

/// Takes a parcel out of an expedition that has not left. Returns `false` if it was not in it.
pub async fn leave(executor: impl PgExecutor<'_>, item_id: Uuid, expedition_id: Uuid) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "UPDATE shippings s SET expedition_id = NULL FROM items i
         WHERE i.id = $1 AND s.transport_order_id = i.transport_order_id AND s.expedition_id = $2 AND s.status = 'packing'",
        item_id,
        expedition_id
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// A parcel that will not travel leaves its expedition, unless it is already on its way.
pub async fn ground(executor: impl PgExecutor<'_>, request_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE shippings s SET expedition_id = NULL FROM transport_orders t WHERE t.id = s.transport_order_id AND t.request_id = $1 AND s.status = 'packing'",
        request_id
    )
    .execute(executor)
    .await?;
    Ok(())
}

/// Where a parcel is, if an expedition has it. `None` while it is only in a warehouse.
pub async fn journey(executor: impl PgExecutor<'_>, item_id: Uuid) -> Result<Option<ExpeditionStatus>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT e.status AS "status: ExpeditionStatus" FROM shippings s JOIN items i ON i.transport_order_id = s.transport_order_id JOIN expeditions e ON e.id = s.expedition_id WHERE i.id = $1"#,
        item_id
    )
    .fetch_optional(executor)
    .await
}

/// Stores the status as it is now.
async fn record(connection: &mut PgConnection, id: Uuid, actor_id: Option<Uuid>) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO shipping_events (id, shipping_id, status, expedition_id, actor_id) SELECT $1, id, status, expedition_id, $3 FROM shippings WHERE id = $2",
        Uuid::new_v4(),
        id,
        actor_id,
    )
    .execute(connection)
    .await?;
    Ok(())
}

/// The only place that changes a status. Call with the request locked.
pub async fn set_status(connection: &mut PgConnection, id: Uuid, status: ShippingStatus, actor_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE shippings SET status = $2, status_since = now(), delivered_at = CASE WHEN $2 = 'delivered'::shipping_status THEN now() END WHERE id = $1",
        id,
        status as ShippingStatus,
    )
    .execute(&mut *connection)
    .await?;
    record(connection, id, Some(actor_id)).await
}

pub struct Locked {
    pub id: Uuid,
    pub request_id: Uuid,
    pub request_status: RequestStatus,
    pub carrier_id: Uuid,
    pub customer_id: Uuid,
    pub reference: String,
    pub product: String,
    pub delivery_mode: DeliveryMode,
    pub city_id: Uuid,
    pub pickup_point_id: Option<Uuid>,
    pub pickup_point: Option<String>,
    pub status: ShippingStatus,
    pub courier_id: Option<Uuid>,
    pub code: CodeSeed,
    pub hold: Option<Hold>,
    /// After too many wrong codes.
    pub is_locked: bool,
}

/// What the customer's code is computed from.
#[derive(Clone, Copy)]
pub struct CodeSeed {
    pub shipping_id: Uuid,
    pub version: i32,
    pub digits: i32,
}

/// Locks the request of a shipping until the transaction ends.
pub async fn lock(connection: &mut PgConnection, id: Uuid) -> Result<Option<Locked>, sqlx::Error> {
    let request_id = sqlx::query_scalar!("SELECT t.request_id FROM shippings s JOIN transport_orders t ON t.id = s.transport_order_id WHERE s.id = $1", id)
        .fetch_optional(&mut *connection)
        .await?;
    match request_id.flatten() {
        Some(request_id) => lock_of_request(connection, request_id).await,
        None => Ok(None),
    }
}

/// `None` if nothing travels for this request yet.
pub async fn lock_of_request(connection: &mut PgConnection, request_id: Uuid) -> Result<Option<Locked>, sqlx::Error> {
    sqlx::query!("SELECT id FROM requests WHERE id = $1 FOR UPDATE", request_id).fetch_optional(&mut *connection).await?;
    // A statement of its own: it must see what happened while the lock was awaited.
    let row = sqlx::query!(
        r#"SELECT s.id, r.status AS "request_status: RequestStatus", t.organisation_id, r.customer_id, r.reference, r.product,
                  t.delivery_mode AS "delivery_mode: DeliveryMode", r.city_id, r.pickup_point_id, w.name AS "pickup_point?", s.status AS "status: ShippingStatus",
                  s.courier_id, s.code_version, s.code_digits, h.hold AS "hold: Hold", s.wrong_codes >= n.delivery_code_attempts AS "is_locked!"
           FROM shippings s JOIN transport_orders t ON t.id = s.transport_order_id JOIN requests r ON r.id = t.request_id
           JOIN holds h ON h.request_id = r.id CROSS JOIN settings n LEFT JOIN sites w ON w.id = r.pickup_point_id WHERE r.id = $1"#,
        request_id
    )
    .fetch_optional(connection)
    .await?;
    Ok(row.map(|row| Locked {
        id: row.id,
        request_id,
        request_status: row.request_status,
        carrier_id: row.organisation_id,
        customer_id: row.customer_id,
        reference: row.reference,
        product: row.product,
        delivery_mode: row.delivery_mode,
        city_id: row.city_id,
        pickup_point_id: row.pickup_point_id,
        pickup_point: row.pickup_point,
        status: row.status,
        courier_id: row.courier_id,
        code: CodeSeed {
            shipping_id: row.id,
            version: row.code_version,
            digits: row.code_digits,
        },
        hold: row.hold,
        is_locked: row.is_locked,
    }))
}

/// For the customer's page, once the parcel can be handed over.
pub async fn code_of_customer(executor: impl PgExecutor<'_>, request_id: Uuid) -> Result<Option<CodeSeed>, sqlx::Error> {
    sqlx::query_as!(
        CodeSeed,
        r#"SELECT s.id AS shipping_id, s.code_version AS version, s.code_digits AS digits FROM shippings s JOIN transport_orders t ON t.id = s.transport_order_id
           WHERE t.request_id = $1 AND (s.status = 'ready' OR (s.status = 'delivering' AND t.delivery_mode = 'home'))"#,
        request_id
    )
    .fetch_optional(executor)
    .await
}

/// Someone entered a code. Call with the request locked.
pub async fn record_code(connection: &mut PgConnection, shipping: &Locked, actor_id: Uuid, correct: bool) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO code_attempts (id, shipping_id, actor_id, site_id, correct) VALUES ($1, $2, $3, $4, $5)",
        Uuid::new_v4(),
        shipping.id,
        actor_id,
        shipping.pickup_point_id,
        correct,
    )
    .execute(&mut *connection)
    .await?;
    if !correct {
        sqlx::query!("UPDATE shippings SET wrong_codes = wrong_codes + 1 WHERE id = $1", shipping.id)
            .execute(connection)
            .await?;
    }
    Ok(())
}

/// The old code is worth nothing any more. Returns what the new one is computed from.
pub async fn renew_code(executor: impl PgExecutor<'_>, id: Uuid) -> Result<CodeSeed, sqlx::Error> {
    sqlx::query_as!(
        CodeSeed,
        "UPDATE shippings SET code_version = code_version + 1, wrong_codes = 0 WHERE id = $1 RETURNING id AS shipping_id, code_version AS version, code_digits AS digits",
        id
    )
    .fetch_one(executor)
    .await
}

/// Records a home delivery that failed. After too many, the parcel waits for an admin.
pub async fn fail(connection: &mut PgConnection, id: Uuid, courier_id: Uuid, reason: AttemptReason, note: &str) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO delivery_attempts (id, shipping_id, courier_id, reason, note) VALUES ($1, $2, $3, $4, $5)",
        Uuid::new_v4(),
        id,
        courier_id,
        reason as AttemptReason,
        note,
    )
    .execute(&mut *connection)
    .await?;
    sqlx::query!(
        "UPDATE shippings s SET failed_attempts = s.failed_attempts + 1, held_at = CASE WHEN s.failed_attempts + 1 >= n.delivery_attempts THEN now() END FROM settings n WHERE s.id = $1",
        id
    )
    .execute(connection)
    .await?;
    Ok(())
}

pub async fn set_override(executor: impl PgExecutor<'_>, id: Uuid, reason: &str) -> Result<(), sqlx::Error> {
    sqlx::query!("UPDATE shippings SET override_reason = $2 WHERE id = $1", id, reason).execute(executor).await?;
    Ok(())
}

/// The courier may try again.
pub async fn retry(executor: impl PgExecutor<'_>, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!("UPDATE shippings SET failed_attempts = 0, held_at = NULL WHERE id = $1", id).execute(executor).await?;
    Ok(())
}

pub async fn set_address(executor: impl PgExecutor<'_>, request_id: Uuid, address: &Address) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE requests SET district = $2, description = $3, landmarks = $4, latitude_e6 = $5, longitude_e6 = $6, phone = $7 WHERE id = $1 AND delivery_mode = 'home'",
        request_id,
        address.district,
        address.description,
        address.landmarks,
        address.position.map(|position| position.latitude_e6),
        address.position.map(|position| position.longitude_e6),
        address.phone.as_str(),
    )
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn set_courier(executor: impl PgExecutor<'_>, id: Uuid, courier_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!("UPDATE shippings SET courier_id = $2 WHERE id = $1", id, courier_id).execute(executor).await?;
    Ok(())
}

/// The active members with one of these roles, by name.
pub async fn members(executor: impl PgExecutor<'_>, organisation_id: Uuid, roles: &[OrganisationRole]) -> Result<Vec<Courier>, sqlx::Error> {
    sqlx::query_as!(
        Courier,
        r#"SELECT u.id AS user_id, u.first_name || ' ' || u.last_name AS "name!" FROM memberships m JOIN users u ON u.id = m.user_id
           WHERE m.organisation_id = $1 AND m.roles && $2 AND u.suspended_at IS NULL ORDER BY 2, 1"#,
        organisation_id,
        roles as &[OrganisationRole],
    )
    .fetch_all(executor)
    .await
}

/// Which parcels a member works on.
pub enum Work<'a> {
    /// All of them, in the destination country.
    All,
    /// This courier's.
    Courier(Uuid),
    /// Coming to these pickup points, or waiting there. Without the address and the phone number.
    PickupPoints(&'a SiteScope),
}

/// The ones that waited longest first.
pub async fn deliveries(executor: impl PgExecutor<'_>, organisation_id: Uuid, work: &Work<'_>) -> Result<Vec<Delivery>, sqlx::Error> {
    let (courier_id, at_pickup_points) = match work {
        Work::All => (None, false),
        Work::Courier(id) => (Some(*id), false),
        Work::PickupPoints(_) => (None, true),
    };
    let sites = match work {
        Work::PickupPoints(SiteScope::Only(sites)) => Some(sites.as_slice()),
        _ => None,
    };
    let rows = sqlx::query!(
        r#"SELECT s.id, r.reference, s.status AS "status: ShippingStatus", extract(epoch FROM s.status_since)::bigint AS "since!", t.delivery_mode AS "delivery_mode: DeliveryMode",
                  u.first_name || ' ' || u.last_name AS "customer!", c.name AS city, w.name AS "pickup_point?",
                  r.district, r.description, r.landmarks, r.latitude_e6, r.longitude_e6, r.phone AS "phone: Phone",
                  s.courier_id, k.first_name || ' ' || k.last_name AS courier, s.failed_attempts, h.hold AS "hold: Hold", s.wrong_codes >= n.delivery_code_attempts AS "is_locked!"
           FROM shippings s JOIN transport_orders t ON t.id = s.transport_order_id JOIN requests r ON r.id = t.request_id
           JOIN users u ON u.id = r.customer_id JOIN cities c ON c.id = r.city_id JOIN holds h ON h.request_id = r.id CROSS JOIN settings n
           LEFT JOIN sites w ON w.id = r.pickup_point_id LEFT JOIN users k ON k.id = s.courier_id
           WHERE t.organisation_id = $1 AND r.status = 'ordered' AND s.status IN ('arrived', 'delivering', 'ready')
             AND ($2::uuid IS NULL OR s.courier_id = $2)
             AND (NOT $3 OR (t.delivery_mode = 'pickup_point' AND s.status <> 'arrived' AND ($4::uuid[] IS NULL OR r.pickup_point_id = ANY ($4))))
           ORDER BY s.status_since, s.id"#,
        organisation_id,
        courier_id,
        at_pickup_points,
        sites,
    )
    .fetch_all(executor)
    .await?;
    let deliveries = rows.into_iter().map(|row| Delivery {
        id: row.id,
        reference: row.reference,
        status: row.status,
        since: row.since,
        delivery_mode: row.delivery_mode,
        customer: row.customer,
        city: row.city,
        pickup_point: row.pickup_point,
        home: home(row.district, row.description, row.landmarks),
        position: row.latitude_e6.zip(row.longitude_e6).map(|(latitude_e6, longitude_e6)| Position { latitude_e6, longitude_e6 }),
        phone: row.phone,
        courier: row.courier_id.zip(row.courier).map(|(user_id, name)| Courier { user_id, name }),
        failed_attempts: row.failed_attempts,
        hold: row.hold,
        is_locked: row.is_locked,
    });
    Ok(deliveries.collect())
}

fn home(district: Option<String>, description: Option<String>, landmarks: Option<String>) -> Option<Home> {
    Some(Home {
        district: district?,
        description: description?,
        landmarks: landmarks?,
    })
}

/// `None` until the parcel is checked.
pub async fn label(executor: impl PgExecutor<'_>, organisation_id: Uuid, item_id: Uuid) -> Result<Option<Label>, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT r.reference, o.name AS carrier, s.country AS origin, c.country AS destination, t.mode AS "mode: TransportMode",
                  u.first_name || ' ' || u.last_name AS "customer!", c.name AS city, r.district, r.description, r.landmarks, w.name AS "pickup_point?"
           FROM items i JOIN transport_orders t ON t.id = i.transport_order_id JOIN requests r ON r.id = t.request_id
           JOIN organisations o ON o.id = t.organisation_id JOIN stores s ON s.id = r.store_id
           JOIN users u ON u.id = r.customer_id JOIN cities c ON c.id = r.city_id LEFT JOIN sites w ON w.id = r.pickup_point_id
           WHERE i.id = $1 AND t.organisation_id = $2 AND i.status = 'received' AND r.status = 'ordered'"#,
        item_id,
        organisation_id
    )
    .fetch_optional(executor)
    .await?;
    Ok(row.map(|row| Label {
        reference: row.reference,
        carrier: row.carrier,
        origin: row.origin,
        destination: row.destination,
        mode: row.mode,
        customer: row.customer,
        city: row.city,
        home: home(row.district, row.description, row.landmarks),
        pickup_point: row.pickup_point,
    }))
}

pub async fn for_admin(connection: &mut PgConnection, request_id: Uuid) -> Result<Option<AdminShipping>, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT s.id, s.status AS "status: ShippingStatus", e.reference AS "expedition?", k.first_name || ' ' || k.last_name AS courier,
                  s.held_at IS NOT NULL AS "is_held!", s.wrong_codes >= n.delivery_code_attempts AS "is_locked!"
           FROM shippings s JOIN transport_orders t ON t.id = s.transport_order_id CROSS JOIN settings n
           LEFT JOIN expeditions e ON e.id = s.expedition_id LEFT JOIN users k ON k.id = s.courier_id WHERE t.request_id = $1"#,
        request_id
    )
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let failures = sqlx::query_as!(
        FailedAttempt,
        r#"SELECT a.reason AS "reason: AttemptReason", a.note, u.first_name || ' ' || u.last_name AS courier, extract(epoch FROM a.created_at)::bigint AS "at!"
           FROM delivery_attempts a LEFT JOIN users u ON u.id = a.courier_id WHERE a.shipping_id = $1 ORDER BY a.created_at, a.id"#,
        row.id
    )
    .fetch_all(&mut *connection)
    .await?;
    let events = sqlx::query_as!(
        ShippingEvent,
        r#"SELECT status AS "status: ShippingStatus", extract(epoch FROM created_at)::bigint AS "at!" FROM shipping_events WHERE shipping_id = $1 ORDER BY created_at, status, id"#,
        row.id
    )
    .fetch_all(connection)
    .await?;
    Ok(Some(AdminShipping {
        status: row.status,
        expedition: row.expedition,
        courier: row.courier,
        is_held: row.is_held,
        is_locked: row.is_locked,
        failures,
        events,
    }))
}
