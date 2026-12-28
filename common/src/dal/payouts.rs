//! Money that an admin sends.

use super::ledger::{self, Entry};
use crate::model::enums::{LedgerAccount, PayoutKind, PayoutStatus};
use crate::model::offer::share_of;
use crate::model::payment::{Payout, Recovery};
use crate::model::phone::Phone;
use crate::model::places::EURO;
use rust_decimal::Decimal;
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

/// Gives back everything that a payment brought.
pub async fn refund(executor: impl PgExecutor<'_>, payment_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO payouts (id, request_id, kind, status, payment_id, amount, currency, euros)
         SELECT $1, p.request_id, 'refund', 'due', p.id, p.received, x.currency, p.received_euros
         FROM payments p JOIN offer_options x ON x.id = p.option_id WHERE p.id = $2",
        Uuid::new_v4(),
        payment_id,
    )
    .execute(executor)
    .await?;
    Ok(())
}

/// Call with the order locked.
pub async fn create_advance(executor: impl PgExecutor<'_>, request_id: Uuid, shopper_id: Uuid, euros: Decimal) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO payouts (id, request_id, kind, status, shopper_id, amount, currency, euros) VALUES ($1, $2, 'advance', 'due', $3, $4, $5, $4)",
        Uuid::new_v4(),
        request_id,
        shopper_id,
        euros,
        EURO,
    )
    .execute(executor)
    .await?;
    Ok(())
}

/// Returns `false` once the advance was sent, or the carrier has checked the parcel.
pub async fn change_advance(executor: impl PgExecutor<'_>, request_id: Uuid, euros: Decimal) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "UPDATE payouts SET amount = $2, euros = $2 WHERE request_id = $1 AND kind = 'advance' AND status = 'due'
           AND NOT EXISTS (SELECT 1 FROM items i JOIN transport_orders t ON t.id = i.transport_order_id WHERE t.request_id = $1 AND i.status = 'received')",
        request_id,
        euros
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// An advance that was already sent stays, and the shopper owes it.
pub async fn cancel_advance(executor: impl PgExecutor<'_>, request_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!("UPDATE payouts SET status = 'cancelled' WHERE request_id = $1 AND kind = 'advance' AND status = 'due'", request_id)
        .execute(executor)
        .await?;
    Ok(())
}

/// Gives the shopper the rest, once the carrier has received every item. Call with the request locked.
/// Returns the amount if it is new, and `None` if nothing is left. Calling it again follows a change of
/// the advance, until the balance is sent.
pub async fn release_balance(connection: &mut PgConnection, request_id: Uuid) -> Result<Option<Decimal>, sqlx::Error> {
    let order = sqlx::query!(
        r#"SELECT d.shopper_id, o.price, d.commission_bps, a.euros AS advance,
                  NOT EXISTS (SELECT 1 FROM items i JOIN transport_orders t ON t.id = i.transport_order_id WHERE t.request_id = r.id AND i.status <> 'received')
                  AND r.status = 'ordered' AS "is_received!"
           FROM requests r JOIN orders d ON d.request_id = r.id JOIN offer_options x ON x.id = r.accepted_option_id JOIN offers o ON o.id = x.offer_id
           JOIN payouts a ON a.request_id = r.id AND a.kind = 'advance' WHERE r.id = $1"#,
        request_id
    )
    .fetch_optional(&mut *connection)
    .await?;
    let Some(order) = order.filter(|order| order.is_received) else { return Ok(None) };
    let euros = order.price - share_of(order.price, order.commission_bps) - order.advance;
    if euros <= Decimal::ZERO {
        sqlx::query!("DELETE FROM payouts WHERE request_id = $1 AND kind = 'balance' AND status = 'due'", request_id)
            .execute(connection)
            .await?;
        return Ok(None);
    }
    let is_new = sqlx::query_scalar!(
        r#"INSERT INTO payouts (id, request_id, kind, status, shopper_id, amount, currency, euros) VALUES ($1, $2, 'balance', 'due', $3, $4, $5, $4)
           ON CONFLICT (request_id) WHERE kind = 'balance' DO UPDATE SET amount = EXCLUDED.amount, euros = EXCLUDED.euros WHERE payouts.status = 'due'
           RETURNING xmax = 0 AS "is_new!""#,
        Uuid::new_v4(),
        request_id,
        order.shopper_id,
        euros,
        EURO,
    )
    .fetch_optional(connection)
    .await?;
    Ok(is_new.unwrap_or_default().then_some(euros))
}

pub struct Sent {
    pub request_id: Uuid,
    pub kind: PayoutKind,
    pub customer_id: Uuid,
    pub shopper_id: Option<Uuid>,
    /// The request's.
    pub reference: String,
    pub product: String,
    /// Whether the order was refunded before the admin entered this advance.
    pub was_cancelled: bool,
}

/// Records what an admin has sent. Returns `None` if it was recorded before. The money has left, so an
/// advance is recorded even if its order was refunded meanwhile, and with the amount that was sent.
pub async fn set_sent(connection: &mut PgConnection, id: Uuid, amount: Decimal, admin_id: Uuid, transaction: &str) -> Result<Option<Sent>, sqlx::Error> {
    // The request first, like everywhere else.
    sqlx::query!("SELECT r.id FROM requests r JOIN payouts p ON p.request_id = r.id WHERE p.id = $1 FOR UPDATE OF r", id)
        .fetch_optional(&mut *connection)
        .await?;
    let was_cancelled = sqlx::query_scalar!(r#"SELECT status = 'cancelled' AS "cancelled!" FROM payouts WHERE id = $1"#, id)
        .fetch_optional(&mut *connection)
        .await?;
    let row = sqlx::query!(
        r#"UPDATE payouts p SET status = 'sent', sent_at = now(), sent_by = $3, reference = $4,
                  amount = $2, euros = CASE WHEN p.kind = 'advance' THEN $2 ELSE p.euros END
           FROM requests r
           WHERE p.id = $1 AND r.id = p.request_id AND ((p.status = 'due' AND p.amount = $2) OR (p.status <> 'sent' AND p.kind = 'advance'))
           RETURNING p.request_id, p.kind AS "kind: PayoutKind", p.shopper_id, p.euros, r.customer_id, r.reference, r.product"#,
        id,
        amount,
        admin_id,
        transaction,
    )
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let receiver = match row.shopper_id {
        Some(shopper_id) => Entry::of(LedgerAccount::Shopper, shopper_id, row.euros),
        None => Entry::new(LedgerAccount::Customer, row.euros),
    };
    ledger::record(connection, row.request_id, &[receiver, Entry::new(LedgerAccount::Cash, -row.euros)]).await?;
    if row.kind == PayoutKind::Advance {
        release_balance(connection, row.request_id).await?;
    }
    Ok(Some(Sent {
        request_id: row.request_id,
        kind: row.kind,
        customer_id: row.customer_id,
        shopper_id: row.shopper_id,
        reference: row.reference,
        product: row.product,
        was_cancelled: was_cancelled.unwrap_or_default(),
    }))
}

/// What is due, the oldest first. The others, the newest first.
pub async fn for_admin(executor: impl PgExecutor<'_>, status: PayoutStatus, page: i64, page_size: i64) -> Result<Vec<Payout>, sqlx::Error> {
    sqlx::query_as!(
        Payout,
        r#"SELECT p.id, p.request_id, r.reference, p.kind AS "kind: PayoutKind", p.status AS "status: PayoutStatus",
                  coalesce(g.name, c.first_name || ' ' || c.last_name) AS "receiver!",
                  CASE WHEN p.kind = 'refund' THEN coalesce(m.payer_phone, c.phone)
                       ELSE (SELECT u.phone FROM memberships w JOIN users u ON u.id = w.user_id WHERE w.organisation_id = p.shopper_id AND 'owner' = ANY (w.roles))
                  END AS "phone: Phone",
                  p.amount, p.currency, extract(epoch FROM p.created_at)::bigint AS "created_at!", extract(epoch FROM p.sent_at)::bigint AS sent_at,
                  p.reference AS transaction
           FROM payouts p JOIN requests r ON r.id = p.request_id JOIN users c ON c.id = r.customer_id
           LEFT JOIN payments m ON m.id = p.payment_id LEFT JOIN organisations g ON g.id = p.shopper_id
           WHERE p.status = $1
           ORDER BY CASE WHEN p.status = 'due' THEN p.created_at END, coalesce(p.sent_at, p.created_at) DESC, p.id LIMIT $2 OFFSET $3"#,
        status as PayoutStatus,
        page_size,
        page * page_size,
    )
    .fetch_all(executor)
    .await
}

/// Advances of orders that were then refunded.
pub async fn recoveries(executor: impl PgExecutor<'_>) -> Result<Vec<Recovery>, sqlx::Error> {
    sqlx::query_as!(
        Recovery,
        r#"SELECT r.id AS request_id, r.reference, g.name AS shopper, sum(e.euros) AS "euros!"
           FROM ledger_entries e JOIN requests r ON r.id = e.request_id JOIN organisations g ON g.id = e.organisation_id
           WHERE e.account = 'shopper' AND r.status = 'refunded'
           GROUP BY r.id, g.name HAVING sum(e.euros) > 0 ORDER BY r.status_since, r.id"#
    )
    .fetch_all(executor)
    .await
}
