//! What shoppers do once a customer has paid. Every change locks the request first, and never the
//! shopper: whoever stops them locks them first, and their orders next.

use super::ledger::{self, Entry};
use super::requests::set_status;
use super::{parcels, payouts, shippings};
use crate::model::enums::{LedgerAccount, ParcelStatus, PayoutStatus, RequestStatus, TransportMode};
use crate::model::offer::{Rates, share_of};
use crate::model::order::{AdminOrder, Order, ShipTo, ShopperPayout};
use rust_decimal::Decimal;
use sqlx::{PgConnection, PgExecutor};
use std::collections::HashMap;
use uuid::Uuid;

/// Starts the shopper's time, with the rates of today. Returns how many hours they have.
pub async fn create(executor: impl PgExecutor<'_>, request_id: Uuid, shopper_id: Uuid) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar!(
        r#"INSERT INTO orders (request_id, shopper_id, deadline, commission_bps, advance_bps, price_tolerance_bps)
         SELECT $1, $2, now() + make_interval(hours => order_deadline_hours), commission_bps, advance_bps, price_tolerance_bps FROM settings
         RETURNING round(extract(epoch FROM deadline - now()) / 3600)::int AS "hours!""#,
        request_id,
        shopper_id,
    )
    .fetch_one(executor)
    .await
}

pub struct Locked {
    pub request_id: Uuid,
    pub shopper_id: Uuid,
    pub customer_id: Uuid,
    pub reference: String,
    pub product: String,
    pub quantity: i32,
    pub status: RequestStatus,
    /// Whether the shopper's time is over.
    pub late: bool,
    pub item_price: Option<Decimal>,
    /// The shopper's price, and what the customer paid, in euros.
    pub price: Decimal,
    pub total: Decimal,
    /// What the customer accepted.
    pub option_id: Uuid,
    pub carrier_id: Uuid,
    commission_bps: i32,
    advance_bps: i32,
    pub price_tolerance_bps: i32,
}

impl Locked {
    pub fn rates(&self) -> Rates {
        Rates {
            commission_bps: self.commission_bps,
            advance_bps: self.advance_bps,
        }
    }
}

/// Locks the request until the transaction ends.
pub async fn lock(connection: &mut PgConnection, request_id: Uuid) -> Result<Option<Locked>, sqlx::Error> {
    sqlx::query_as!(
        Locked,
        r#"SELECT r.id AS request_id, d.shopper_id, r.customer_id, r.reference, r.product, r.quantity, r.status AS "status: RequestStatus", d.deadline <= now() AS "late!",
                  d.item_price, o.price, x.total_euros AS total, x.id AS option_id, x.organisation_id AS carrier_id, d.commission_bps, d.advance_bps, d.price_tolerance_bps
           FROM requests r JOIN orders d ON d.request_id = r.id JOIN offer_options x ON x.id = r.accepted_option_id JOIN offers o ON o.id = x.offer_id
           WHERE r.id = $1 FOR UPDATE OF r, d"#,
        request_id
    )
    .fetch_optional(connection)
    .await
}

/// The next order whose shopper did not buy in time, unless another instance has it.
pub async fn next_late(executor: impl PgExecutor<'_>) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT r.id FROM requests r JOIN orders d ON d.request_id = r.id
         WHERE r.status IN ('paid', 'confirmed') AND d.deadline <= now()
         ORDER BY d.deadline, r.id LIMIT 1 FOR UPDATE OF r SKIP LOCKED"
    )
    .fetch_optional(executor)
    .await
}

/// Orders that this shopper has not bought yet. Call with the shopper locked.
pub async fn unfinished(executor: impl PgExecutor<'_>, shopper_id: Uuid) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT r.id FROM requests r JOIN orders d ON d.request_id = r.id
         WHERE d.shopper_id = $1 AND r.status IN ('paid', 'confirmed') ORDER BY r.id FOR UPDATE OF r",
        shopper_id
    )
    .fetch_all(executor)
    .await
}

/// The goods are in the shop, at this price for one. Call with the order locked.
pub async fn confirm(connection: &mut PgConnection, order: &Locked, item_price: Decimal, advance: Decimal, actor_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!("UPDATE orders SET item_price = $2 WHERE request_id = $1", order.request_id, item_price)
        .execute(&mut *connection)
        .await?;
    payouts::create_advance(&mut *connection, order.request_id, order.shopper_id, advance).await?;
    set_status(connection, order.request_id, RequestStatus::Confirmed, Some(actor_id)).await
}

/// The shopper bought the goods. The customer's money now belongs to those who did the work. Call
/// with the order locked.
pub async fn purchase(connection: &mut PgConnection, order: &Locked, store_reference: &str, actor_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!("UPDATE orders SET store_reference = $2 WHERE request_id = $1", order.request_id, store_reference)
        .execute(&mut *connection)
        .await?;
    let transport = order.total - order.price;
    let from_shopper = share_of(order.price, order.commission_bps);
    let from_carrier = share_of(transport, order.commission_bps);
    let entries = [
        Entry::new(LedgerAccount::Customer, order.total),
        Entry::of(LedgerAccount::Shopper, order.shopper_id, from_shopper - order.price),
        Entry::of(LedgerAccount::Carrier, order.carrier_id, from_carrier - transport),
        Entry::new(LedgerAccount::Commission, -from_shopper - from_carrier),
    ];
    ledger::record(connection, order.request_id, &entries).await?;
    parcels::create(connection, order.request_id).await?;
    set_status(connection, order.request_id, RequestStatus::Ordered, Some(actor_id)).await
}

/// Gives the customer everything back. Call with the order locked.
pub async fn refund(connection: &mut PgConnection, request_id: Uuid, actor_id: Option<Uuid>) -> Result<(), sqlx::Error> {
    let payment_id = sqlx::query_scalar!("SELECT id FROM payments WHERE request_id = $1 AND status = 'accepted' AND difference_id IS NULL", request_id)
        .fetch_one(&mut *connection)
        .await?;
    payouts::refund(&mut *connection, payment_id).await?;
    payouts::cancel_advance(&mut *connection, request_id).await?;
    set_status(connection, request_id, RequestStatus::Refunded, actor_id).await
}

/// The carrier lost or damaged goods that the shopper bought well. The customer gets everything back, the
/// carrier earns nothing, and we pay for the rest. Call with the order locked.
pub async fn refund_loss(connection: &mut PgConnection, order: &Locked, actor_id: Uuid) -> Result<(), sqlx::Error> {
    let request_id = order.request_id;
    let earned = sqlx::query_scalar!(
        r#"SELECT coalesce(-sum(euros), 0) AS "euros!" FROM ledger_entries WHERE request_id = $1 AND account = 'carrier'"#,
        request_id
    )
    .fetch_one(&mut *connection)
    .await?;
    let entries = [
        Entry::new(LedgerAccount::Customer, -order.total),
        Entry::of(LedgerAccount::Carrier, order.carrier_id, earned),
        Entry::new(LedgerAccount::Commission, order.total - earned),
    ];
    ledger::record(&mut *connection, request_id, &entries).await?;
    shippings::ground(&mut *connection, request_id).await?;
    let payment_id = sqlx::query_scalar!("SELECT id FROM payments WHERE request_id = $1 AND status = 'accepted' AND difference_id IS NULL", request_id)
        .fetch_one(&mut *connection)
        .await?;
    payouts::refund(&mut *connection, payment_id).await?;
    set_status(connection, request_id, RequestStatus::Refunded, Some(actor_id)).await
}

pub async fn set_verified_price(executor: impl PgExecutor<'_>, request_id: Uuid, price: Decimal) -> Result<(), sqlx::Error> {
    sqlx::query!("UPDATE orders SET verified_price = $2 WHERE request_id = $1", request_id, price).execute(executor).await?;
    Ok(())
}

fn payout(euros: Option<Decimal>, status: Option<PayoutStatus>) -> Option<ShopperPayout> {
    euros.zip(status).map(|(euros, status)| ShopperPayout { euros, status })
}

/// What needs work first, by deadline. Then the others, the newest first.
pub async fn of_shopper(connection: &mut PgConnection, shopper_id: Uuid) -> Result<Vec<Order>, sqlx::Error> {
    let places = sqlx::query!(
        r#"SELECT DISTINCT r.id AS request_id, w.id, w.name, w.address, w.landmarks, c.name AS city
           FROM orders d JOIN requests r ON r.id = d.request_id JOIN stores s ON s.id = r.store_id JOIN offer_options x ON x.id = r.accepted_option_id
           JOIN sites w ON w.organisation_id = x.organisation_id JOIN cities c ON c.id = w.city_id AND c.country = s.country
           WHERE d.shopper_id = $1 AND w.status = 'active' AND w.kind IN ('office', 'warehouse')
           ORDER BY w.name, w.id"#,
        shopper_id
    )
    .fetch_all(&mut *connection)
    .await?;
    let mut ship_to: HashMap<Uuid, Vec<ShipTo>> = HashMap::new();
    for row in places {
        ship_to.entry(row.request_id).or_default().push(ShipTo {
            name: row.name,
            address: row.address,
            landmarks: row.landmarks,
            city: row.city,
        });
    }
    let rows = sqlx::query!(
        r#"SELECT r.id, r.reference, r.status AS "status: RequestStatus", s.name AS store, r.url, r.product, r.variant, r.quantity, o.price,
                  extract(epoch FROM d.deadline)::bigint AS "deadline!", d.store_reference, g.name AS carrier, x.mode AS "mode: TransportMode",
                  a.euros AS "advance?", a.status AS "advance_status?: PayoutStatus", b.euros AS "balance?", b.status AS "balance_status?: PayoutStatus",
                  d.commission_bps
           FROM orders d JOIN requests r ON r.id = d.request_id JOIN stores s ON s.id = r.store_id JOIN offer_options x ON x.id = r.accepted_option_id
           JOIN offers o ON o.id = x.offer_id JOIN organisations g ON g.id = x.organisation_id
           LEFT JOIN payouts a ON a.request_id = r.id AND a.kind = 'advance' LEFT JOIN payouts b ON b.request_id = r.id AND b.kind = 'balance'
           WHERE d.shopper_id = $1
           ORDER BY CASE WHEN r.status IN ('paid', 'confirmed') THEN d.deadline END NULLS LAST, d.deadline DESC, r.id"#,
        shopper_id
    )
    .fetch_all(&mut *connection)
    .await?;
    let mut parcels = parcels::of_shopper(connection, shopper_id).await?;
    let orders = rows.into_iter().map(|row| Order {
        request_id: row.id,
        reference: row.reference,
        // For the shopper, goods that the carrier lost after checking them are a finished order.
        status: match parcels.get(&row.id) {
            Some(parcel) if row.status == RequestStatus::Refunded && parcel.status == ParcelStatus::Received => RequestStatus::Closed,
            _ => row.status,
        },
        store: row.store,
        url: row.url,
        product: row.product,
        variant: row.variant,
        quantity: row.quantity,
        price: row.price,
        deadline: row.deadline,
        store_reference: row.store_reference,
        carrier: row.carrier,
        mode: row.mode,
        ship_to: ship_to.remove(&row.id).unwrap_or_default(),
        expected_balance: row.advance.map(|advance| row.price - share_of(row.price, row.commission_bps) - advance),
        advance: payout(row.advance, row.advance_status),
        balance: payout(row.balance, row.balance_status),
        parcel: parcels.remove(&row.id),
        test_number: None,
    });
    Ok(orders.collect())
}

pub async fn for_admin(connection: &mut PgConnection, request_id: Uuid) -> Result<Option<AdminOrder>, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT extract(epoch FROM d.deadline)::bigint AS "deadline!", d.item_price, d.verified_price, d.store_reference,
                  a.euros AS "advance?", a.status AS "advance_status?: PayoutStatus", b.euros AS "balance?", b.status AS "balance_status?: PayoutStatus"
           FROM orders d LEFT JOIN payouts a ON a.request_id = d.request_id AND a.kind = 'advance'
           LEFT JOIN payouts b ON b.request_id = d.request_id AND b.kind = 'balance' WHERE d.request_id = $1"#,
        request_id
    )
    .fetch_optional(&mut *connection)
    .await?;
    let parcel = parcels::for_admin(connection, request_id).await?;
    Ok(row.map(|row| AdminOrder {
        deadline: row.deadline,
        item_price: row.item_price,
        verified_price: row.verified_price,
        store_reference: row.store_reference,
        advance: payout(row.advance, row.advance_status),
        balance: payout(row.balance, row.balance_status),
        parcel,
    }))
}
