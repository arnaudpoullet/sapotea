//! What carriers receive. Every change locks the request first, then the item.

use super::{differences, shippings};
use crate::model::access::SiteScope;
use crate::model::enums::{DeliveryMode, DifferenceStatus, InboundStatus, ParcelStatus, ProblemKind, ProblemOutcome, ShippingStatus, TransportMode};
use crate::model::organisation::Membership;
use crate::model::parcel::{AdminParcel, CarrierParcel, Contents, CustomerParcel, Difference, Inbound, ParcelEvent, ParcelView, PastProblem, Problem, ShopperParcel};
use crate::model::shipping::CustomerShipping;
use sqlx::{PgConnection, PgExecutor};
use std::collections::HashMap;
use uuid::Uuid;

/// The carrier's side of an order that was just bought: one transport order with one item. Call with
/// the request locked.
pub async fn create(connection: &mut PgConnection, request_id: Uuid) -> Result<(), sqlx::Error> {
    let (transport_order_id, item_id) = (Uuid::new_v4(), Uuid::new_v4());
    sqlx::query!(
        "INSERT INTO transport_orders (id, source, request_id, organisation_id, mode, delivery_mode)
         SELECT $1, 'sapotea', r.id, x.organisation_id, x.mode, r.delivery_mode
         FROM requests r JOIN offer_options x ON x.id = r.accepted_option_id WHERE r.id = $2",
        transport_order_id,
        request_id
    )
    .execute(&mut *connection)
    .await?;
    sqlx::query!("INSERT INTO items (id, transport_order_id, status) VALUES ($1, $2, 'created')", item_id, transport_order_id)
        .execute(&mut *connection)
        .await?;
    record(connection, item_id, None).await
}

/// Stores the item's status and place as they are now.
async fn record(connection: &mut PgConnection, item_id: Uuid, actor_id: Option<Uuid>) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO item_events (id, item_id, status, site_id, actor_id) SELECT $1, id, status, site_id, $3 FROM items WHERE id = $2",
        Uuid::new_v4(),
        item_id,
        actor_id,
    )
    .execute(connection)
    .await?;
    Ok(())
}

/// The item of an order. There is only one for now.
pub async fn item_of(executor: impl PgExecutor<'_>, request_id: Uuid) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT i.id FROM items i JOIN transport_orders t ON t.id = i.transport_order_id WHERE t.request_id = $1 ORDER BY i.created_at, i.id LIMIT 1",
        request_id
    )
    .fetch_optional(executor)
    .await
}

pub struct Locked {
    pub item_id: Uuid,
    pub request_id: Uuid,
    pub carrier_id: Uuid,
    pub status: ParcelStatus,
    pub site_id: Option<Uuid>,
}

/// Locks the request and its item until the transaction ends.
pub async fn lock(connection: &mut PgConnection, item_id: Uuid) -> Result<Option<Locked>, sqlx::Error> {
    sqlx::query!(
        "SELECT r.id FROM requests r JOIN transport_orders t ON t.request_id = r.id JOIN items i ON i.transport_order_id = t.id WHERE i.id = $1 FOR UPDATE OF r",
        item_id
    )
    .fetch_optional(&mut *connection)
    .await?;
    // A statement of its own: it must see what happened while the lock was awaited.
    sqlx::query_as!(
        Locked,
        r#"SELECT i.id AS item_id, t.request_id AS "request_id!", t.organisation_id AS carrier_id, i.status AS "status: ParcelStatus", i.site_id
           FROM items i JOIN transport_orders t ON t.id = i.transport_order_id WHERE i.id = $1 AND t.request_id IS NOT NULL FOR UPDATE OF i"#,
        item_id
    )
    .fetch_optional(connection)
    .await
}

/// Moves an item forwards, and to a site if one is given. Returns `false`, and changes nothing, if it is
/// already there or further. Call with the item locked.
pub async fn advance(connection: &mut PgConnection, item_id: Uuid, status: ParcelStatus, site_id: Option<Uuid>, actor_id: Option<Uuid>) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "UPDATE items SET status = $2, status_since = now(), site_id = coalesce($3, site_id) WHERE id = $1 AND status < $2",
        item_id,
        status as ParcelStatus,
        site_id,
    )
    .execute(&mut *connection)
    .await?;
    let moved = result.rows_affected() == 1;
    if moved {
        record(connection, item_id, actor_id).await?;
    }
    Ok(moved)
}

/// Whether this site of the item's carrier takes parcels from the store's country.
pub async fn receives(executor: impl PgExecutor<'_>, item: &Locked, site_id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM sites w JOIN cities c ON c.id = w.city_id JOIN stores s ON s.country = c.country JOIN requests r ON r.store_id = s.id
               WHERE w.id = $1 AND w.organisation_id = $2 AND r.id = $3 AND w.status = 'active' AND w.kind IN ('office', 'warehouse')
           ) AS "receives!""#,
        site_id,
        item.carrier_id,
        item.request_id,
    )
    .fetch_one(executor)
    .await
}

/// A site has it, checked or not. Call with the item locked.
pub async fn put_at(connection: &mut PgConnection, item_id: Uuid, site_id: Uuid, actor_id: Uuid) -> Result<(), sqlx::Error> {
    let result = sqlx::query!(
        "UPDATE items SET status = greatest(status, 'delivered_to_warehouse'), site_id = $2,
                status_since = CASE WHEN status < 'delivered_to_warehouse' THEN now() ELSE status_since END
         WHERE id = $1 AND (status < 'delivered_to_warehouse' OR site_id IS DISTINCT FROM $2)",
        item_id,
        site_id,
    )
    .execute(&mut *connection)
    .await?;
    if result.rows_affected() == 1 {
        record(connection, item_id, Some(actor_id)).await?;
    }
    Ok(())
}

/// The carrier accepts it, with what it found. Call with the item locked.
pub async fn receive(connection: &mut PgConnection, item_id: Uuid, site_id: Uuid, contents: &Contents, actor_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE items SET goods_type_id = $2, package_size_id = $3, weight_g = $4 WHERE id = $1",
        item_id,
        contents.goods_type_id,
        contents.package_size_id,
        contents.weight_g,
    )
    .execute(&mut *connection)
    .await?;
    if !advance(connection, item_id, ParcelStatus::Received, Some(site_id), Some(actor_id)).await? {
        put_at(connection, item_id, site_id, actor_id).await?;
    }
    Ok(())
}

/// Replaces the open one. Returns `false`, and changes nothing, if it says the same. Call with the item locked.
pub async fn open_problem(connection: &mut PgConnection, item_id: Uuid, kind: ProblemKind, note: &str, actor_id: Uuid) -> Result<bool, sqlx::Error> {
    let known = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM problems WHERE item_id = $1 AND closed_at IS NULL AND kind = $2 AND note = $3) AS "known!""#,
        item_id,
        kind as ProblemKind,
        note,
    )
    .fetch_one(&mut *connection)
    .await?;
    if known {
        return Ok(false);
    }
    close_problem(&mut *connection, item_id, ProblemOutcome::Replaced, actor_id).await?;
    sqlx::query!(
        "INSERT INTO problems (id, item_id, kind, note, opened_by) VALUES ($1, $2, $3, $4, $5)",
        Uuid::new_v4(),
        item_id,
        kind as ProblemKind,
        note,
        actor_id,
    )
    .execute(connection)
    .await?;
    Ok(true)
}

/// Returns `false` if none was open.
pub async fn close_problem(executor: impl PgExecutor<'_>, item_id: Uuid, outcome: ProblemOutcome, actor_id: Uuid) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "UPDATE problems SET closed_at = now(), closed_by = $2, outcome = $3 WHERE item_id = $1 AND closed_at IS NULL",
        item_id,
        actor_id,
        outcome as ProblemOutcome,
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// What a member sees: every parcel that no site has yet, and those of their sites. Those that waited
/// longest first, except the received ones, which leave the list with their expedition unless someone looks for them. `search` is a part of the request's reference.
pub async fn of_carrier(executor: impl PgExecutor<'_>, membership: &Membership, view: ParcelView, search: &str, page: i64, page_size: i64) -> Result<Vec<CarrierParcel>, sqlx::Error> {
    let limit = match &membership.access.sites {
        SiteScope::All => None,
        SiteScope::Only(sites) => Some(sites.as_slice()),
    };
    let rows = sqlx::query!(
        r#"SELECT i.id, r.reference, i.status AS "status: ParcelStatus", extract(epoch FROM i.status_since)::bigint AS "since!", s.name AS store, s.country,
                  r.url, r.product, r.variant, r.quantity, c.name AS city, t.delivery_mode AS "delivery_mode: DeliveryMode", t.mode AS "mode: TransportMode",
                  o.goods_type_id AS announced_type, o.package_size_id AS announced_size, o.weight_g AS announced_weight,
                  i.goods_type_id, i.package_size_id, i.weight_g, i.site_id,
                  k.url AS "tracking_url?", k.number AS "number?", k.carrier AS "carrier?", k.status AS "inbound?: InboundStatus", k.provider IS NOT NULL AS "followed?",
                  p.kind AS "kind?: ProblemKind", p.note AS "note?", extract(epoch FROM p.opened_at)::bigint AS opened_at,
                  d.status AS "difference?: DifferenceStatus", d.euros AS "euros?", d.amount AS "amount?", d.currency AS "currency?",
                  h.status AS "shipping?: ShippingStatus"
           FROM items i JOIN transport_orders t ON t.id = i.transport_order_id JOIN requests r ON r.id = t.request_id
           JOIN stores s ON s.id = r.store_id JOIN cities c ON c.id = r.city_id
           JOIN offer_options x ON x.id = r.accepted_option_id JOIN offers o ON o.id = x.offer_id
           LEFT JOIN trackers k ON k.item_id = i.id LEFT JOIN problems p ON p.item_id = i.id AND p.closed_at IS NULL
           LEFT JOIN price_differences d ON d.request_id = r.id AND d.status <> 'cancelled'
           LEFT JOIN shippings h ON h.transport_order_id = t.id AND h.expedition_id IS NOT NULL
           WHERE t.organisation_id = $1 AND r.status = 'ordered' AND ($2::uuid[] IS NULL OR i.site_id IS NULL OR i.site_id = ANY ($2)) AND position(upper($3) IN r.reference) > 0
             AND CASE $4 WHEN 'expected' THEN i.status < 'received' AND p.id IS NULL WHEN 'received' THEN i.status = 'received' AND ($3 <> '' OR coalesce(h.status, 'packing') = 'packing')
                         WHEN 'problem' THEN p.id IS NOT NULL ELSE d.status IS NOT DISTINCT FROM 'due' END
           ORDER BY CASE WHEN $4 <> 'received' THEN i.status_since END, i.status_since DESC, i.id LIMIT $5 OFFSET $6"#,
        membership.organisation_id,
        limit,
        search,
        view.as_ref(),
        page_size,
        page * page_size,
    )
    .fetch_all(executor)
    .await?;
    let parcels = rows.into_iter().map(|row| CarrierParcel {
        id: row.id,
        reference: row.reference,
        status: row.status,
        since: row.since,
        store: row.store,
        url: row.url,
        product: row.product,
        variant: row.variant,
        quantity: row.quantity,
        city: row.city,
        delivery_mode: row.delivery_mode,
        mode: row.mode,
        announced: Contents {
            goods_type_id: row.announced_type,
            package_size_id: row.announced_size,
            weight_g: row.announced_weight,
        },
        checked: match (row.goods_type_id, row.package_size_id, row.weight_g) {
            (Some(goods_type_id), Some(package_size_id), Some(weight_g)) => Some(Contents {
                goods_type_id,
                package_size_id,
                weight_g,
            }),
            _ => None,
        },
        site_id: row.site_id,
        country: row.country,
        inbound: inbound(row.tracking_url, row.number, row.carrier, row.inbound, row.followed),
        problem: problem(row.kind, row.note, row.opened_at),
        difference: match (row.difference, row.euros, row.amount, row.currency) {
            (Some(status), Some(euros), Some(amount), Some(currency)) => Some(Difference { status, euros, amount, currency }),
            _ => None,
        },
        shipping: row.shipping,
    });
    Ok(parcels.collect())
}

fn problem(kind: Option<ProblemKind>, note: Option<String>, opened_at: Option<i64>) -> Option<Problem> {
    Some(Problem {
        kind: kind?,
        note: note?,
        opened_at: opened_at?,
    })
}

fn inbound(url: Option<String>, number: Option<String>, carrier: Option<String>, status: Option<InboundStatus>, followed: Option<bool>) -> Option<Inbound> {
    Some(Inbound {
        url,
        number,
        carrier,
        status: status?,
        followed: followed?,
    })
}

/// By request.
pub async fn of_shopper(executor: impl PgExecutor<'_>, shopper_id: Uuid) -> Result<HashMap<Uuid, ShopperParcel>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"SELECT t.request_id AS "request_id!", i.status AS "status: ParcelStatus", k.url AS "url?", k.number AS "number?", k.carrier AS "carrier?",
                  k.status AS "inbound?: InboundStatus", k.provider IS NOT NULL AS "followed?",
                  p.kind AS "kind?: ProblemKind", p.note AS "note?", extract(epoch FROM p.opened_at)::bigint AS opened_at
           FROM items i JOIN transport_orders t ON t.id = i.transport_order_id JOIN orders d ON d.request_id = t.request_id
           LEFT JOIN trackers k ON k.item_id = i.id LEFT JOIN problems p ON p.item_id = i.id AND p.closed_at IS NULL
           WHERE d.shopper_id = $1"#,
        shopper_id
    )
    .fetch_all(executor)
    .await?;
    let parcels = rows.into_iter().map(|row| {
        let parcel = ShopperParcel {
            status: row.status,
            inbound: inbound(row.url, row.number, row.carrier, row.inbound, row.followed),
            problem: problem(row.kind, row.note, row.opened_at),
        };
        (row.request_id, parcel)
    });
    Ok(parcels.collect())
}

pub async fn of_customer(executor: impl PgExecutor<'_>, request_id: Uuid) -> Result<Option<CustomerParcel>, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT i.status AS "status: ParcelStatus", extract(epoch FROM i.status_since)::bigint AS "since!", k.url AS "tracking_url?",
                  CASE WHEN k.provider IS NOT NULL THEN k.status END AS "inbound: InboundStatus",
                  EXISTS (SELECT 1 FROM problems p WHERE p.item_id = i.id AND p.closed_at IS NULL) AS "has_problem!",
                  s.status AS "shipping?: ShippingStatus", extract(epoch FROM s.status_since)::bigint AS "shipping_since"
           FROM items i JOIN transport_orders t ON t.id = i.transport_order_id LEFT JOIN trackers k ON k.item_id = i.id
           LEFT JOIN shippings s ON s.transport_order_id = t.id
           WHERE t.request_id = $1 ORDER BY i.created_at, i.id LIMIT 1"#,
        request_id
    )
    .fetch_optional(executor)
    .await?;
    Ok(row.map(|row| CustomerParcel {
        status: row.status,
        since: row.since,
        tracking_url: row.tracking_url,
        inbound: row.inbound,
        has_problem: row.has_problem,
        // The server computes the code, which is never stored.
        shipping: row.shipping.zip(row.shipping_since).map(|(status, since)| CustomerShipping { status, since, code: None }),
    }))
}

pub async fn for_admin(connection: &mut PgConnection, request_id: Uuid) -> Result<Option<AdminParcel>, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT i.id, i.status AS "status: ParcelStatus", i.weight_g, coalesce(k.provider = 'stub', false) AS "is_pretend!", k.url AS "url?", k.number AS "number?", k.carrier AS "carrier?",
                  k.status AS "inbound?: InboundStatus", k.provider IS NOT NULL AS "followed?"
           FROM items i JOIN transport_orders t ON t.id = i.transport_order_id LEFT JOIN trackers k ON k.item_id = i.id
           WHERE t.request_id = $1 ORDER BY i.created_at, i.id LIMIT 1"#,
        request_id
    )
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let events = sqlx::query_as!(
        ParcelEvent,
        r#"SELECT e.status AS "status: ParcelStatus", s.name AS "site?", extract(epoch FROM e.created_at)::bigint AS "at!"
           FROM item_events e LEFT JOIN sites s ON s.id = e.site_id WHERE e.item_id = $1 ORDER BY e.created_at, e.status, e.id"#,
        row.id
    )
    .fetch_all(&mut *connection)
    .await?;
    let problems = sqlx::query!(
        r#"SELECT kind AS "kind: ProblemKind", note, extract(epoch FROM opened_at)::bigint AS "opened_at!", extract(epoch FROM closed_at)::bigint AS closed_at
           FROM problems WHERE item_id = $1 ORDER BY opened_at, id"#,
        row.id
    )
    .map(|row| PastProblem {
        problem: Problem {
            kind: row.kind,
            note: row.note,
            opened_at: row.opened_at,
        },
        closed_at: row.closed_at,
    })
    .fetch_all(&mut *connection)
    .await?;
    Ok(Some(AdminParcel {
        status: row.status,
        weight_g: row.weight_g,
        is_pretend: row.is_pretend,
        inbound: inbound(row.url, row.number, row.carrier, row.inbound, row.followed),
        events,
        problems,
        difference: differences::of_request(&mut *connection, request_id).await?,
        shipping: shippings::for_admin(connection, request_id).await?,
    }))
}
