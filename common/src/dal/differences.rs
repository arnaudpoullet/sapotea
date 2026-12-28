//! What a parcel that is heavier than announced adds to the price.

use super::ledger::{self, Entry};
use super::orders::Locked;
use super::{payments, payouts};
use crate::model::enums::{DeliveryMode, DifferenceStatus, LedgerAccount, PaymentStatus};
use crate::model::offer::share_of;
use crate::model::parcel::{Difference, OwnDifference};
use crate::model::places::Currency;
use crate::model::pricing::{Quote, RateCardDetails};
use rust_decimal::Decimal;
use sqlx::types::Json;
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

/// The carrier's prices when the customer accepted them.
pub struct Terms {
    pub card: RateCardDetails,
    pub delivery_mode: DeliveryMode,
    pub city_id: Uuid,
    /// With the rate of the offer.
    pub currency: Currency,
}

/// `None` if the offer was made before we kept its prices.
pub async fn terms(executor: impl PgExecutor<'_>, request_id: Uuid) -> Result<Option<Terms>, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT x.rate_card AS "rate_card: Json<RateCardDetails>", r.delivery_mode AS "delivery_mode: DeliveryMode", r.city_id,
                  c.code, c.decimals, x.per_euro, c.min_difference
           FROM requests r JOIN offer_options x ON x.id = r.accepted_option_id JOIN currencies c ON c.code = x.currency WHERE r.id = $1"#,
        request_id
    )
    .fetch_one(executor)
    .await?;
    Ok(row.rate_card.map(|Json(card)| Terms {
        card,
        delivery_mode: row.delivery_mode,
        city_id: row.city_id,
        currency: Currency {
            code: row.code,
            decimals: row.decimals,
            per_euro: row.per_euro,
            min_difference: row.min_difference,
        },
    }))
}

/// The one that counts, unless the carrier corrected it.
pub async fn of_request(executor: impl PgExecutor<'_>, request_id: Uuid) -> Result<Option<Difference>, sqlx::Error> {
    sqlx::query_as!(
        Difference,
        r#"SELECT status AS "status: DifferenceStatus", euros, amount, currency FROM price_differences WHERE request_id = $1 AND status <> 'cancelled'"#,
        request_id
    )
    .fetch_optional(executor)
    .await
}

/// Without those that we pay ourselves. When nothing is left to pay, the last one that was cancelled, as
/// long as the customer can tell us that they paid it, or we are looking for the money.
pub async fn of_customer(connection: &mut PgConnection, request_id: Uuid) -> Result<Option<OwnDifference>, sqlx::Error> {
    let difference = of_request(&mut *connection, request_id).await?;
    let Some(difference) = difference.filter(|difference| difference.status != DifferenceStatus::Absorbed) else {
        return of_cancelled(connection, request_id).await;
    };
    let payment = payments::of_difference(connection, request_id).await?;
    Ok(Some(OwnDifference { difference, payment }))
}

async fn of_cancelled(connection: &mut PgConnection, request_id: Uuid) -> Result<Option<OwnDifference>, sqlx::Error> {
    let payment = payments::of_cancelled_difference(&mut *connection, request_id).await?;
    let Some(payment) = payment.filter(|payment| payment.declarable || payment.status == PaymentStatus::Cancelled) else {
        return Ok(None);
    };
    let difference = sqlx::query_as!(
        Difference,
        r#"SELECT d.status AS "status: DifferenceStatus", d.euros, d.amount, d.currency
           FROM price_differences d JOIN payments p ON p.difference_id = d.id WHERE p.id = $1"#,
        payment.id
    )
    .fetch_one(connection)
    .await?;
    Ok(Some(OwnDifference { difference, payment: Some(payment) }))
}

/// Whether the customer still owes it. A suspended customer's money goes back.
pub async fn is_payable(executor: impl PgExecutor<'_>, id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM price_differences d JOIN requests r ON r.id = d.request_id JOIN users u ON u.id = r.customer_id
               WHERE d.id = $1 AND d.status = 'due' AND u.suspended_at IS NULL
           ) AS "payable!""#,
        id
    )
    .fetch_one(executor)
    .await
}

/// The id of what the customer still has to pay. Call with the request locked.
pub async fn due(executor: impl PgExecutor<'_>, request_id: Uuid) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!("SELECT id FROM price_differences WHERE request_id = $1 AND status = 'due'", request_id)
        .fetch_optional(executor)
        .await
}

pub enum Changed {
    /// Nothing new to say.
    Same,
    /// The customer has nothing to pay any more.
    Cancelled,
    /// They have to pay this, in their currency.
    Due(Decimal),
    /// They say they paid the last one, and an admin has to look for it first.
    Checking,
}

/// Stores what the parcel now costs more than `quoted` euros at the offer. What was paid, or was too
/// little to ask for, is final. Call with the order locked.
pub async fn change(connection: &mut PgConnection, order: &Locked, quote: &Quote, currency: &Currency) -> Result<Changed, sqlx::Error> {
    let euros = (quote.total() - (order.total - order.price)).max(Decimal::ZERO);
    let current = of_request(&mut *connection, order.request_id).await?;
    let was_due = match current {
        Some(current) if current.status != DifferenceStatus::Due || current.euros == euros => return Ok(Changed::Same),
        current => current.is_some(),
    };
    if was_due {
        let active = payments::lock_active(connection, order.request_id).await?;
        if active.is_some_and(|active| active.status == PaymentStatus::Declared) {
            return Ok(Changed::Checking);
        }
        payments::cancel_active(connection, order.request_id).await?;
        sqlx::query!("UPDATE price_differences SET status = 'cancelled' WHERE request_id = $1 AND status = 'due'", order.request_id)
            .execute(&mut *connection)
            .await?;
    }
    let nothing_due = if was_due { Changed::Cancelled } else { Changed::Same };
    if euros.is_zero() {
        return Ok(nothing_due);
    }
    let amount = currency.from_euros(euros);
    let is_absorbed = amount < currency.min_difference || amount.is_zero();
    let status = if is_absorbed { DifferenceStatus::Absorbed } else { DifferenceStatus::Due };
    sqlx::query!(
        "INSERT INTO price_differences (id, request_id, status, base, surcharge, rule_position, chargeable_g, euros, amount, currency)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        Uuid::new_v4(),
        order.request_id,
        status as DifferenceStatus,
        quote.base,
        quote.surcharge,
        i32::try_from(quote.rule).unwrap_or(i32::MAX),
        quote.chargeable_g,
        euros,
        amount,
        currency.code,
    )
    .execute(&mut *connection)
    .await?;
    if !is_absorbed {
        return Ok(Changed::Due(amount));
    }
    absorb(connection, order, euros).await?;
    Ok(nothing_due)
}

/// The carrier did the work. Our commission pays for it.
async fn absorb(connection: &mut PgConnection, order: &Locked, euros: Decimal) -> Result<(), sqlx::Error> {
    let share = euros - share_of(euros, order.rates().commission_bps);
    let entries = [Entry::of(LedgerAccount::Carrier, order.carrier_id, -share), Entry::new(LedgerAccount::Commission, share)];
    ledger::record(connection, order.request_id, &entries).await
}

/// We pay what a suspended customer still owes. Returns `false`, and changes nothing, if nothing is due
/// or they can pay it themselves. Call with the order locked.
pub async fn waive(connection: &mut PgConnection, order: &Locked) -> Result<bool, sqlx::Error> {
    let euros = sqlx::query_scalar!(
        "UPDATE price_differences d SET status = 'absorbed' FROM users u
         WHERE d.request_id = $1 AND d.status = 'due' AND u.id = $2 AND u.suspended_at IS NOT NULL RETURNING d.euros",
        order.request_id,
        order.customer_id,
    )
    .fetch_optional(&mut *connection)
    .await?;
    let Some(euros) = euros else { return Ok(false) };
    absorb(connection, order, euros).await?;
    Ok(true)
}

/// The parcel is lost or damaged: the customer owes nothing for its weight, and gets back what they paid.
/// Returns whether money goes back. What we paid ourselves stays. Call with the order locked.
pub async fn cancel(connection: &mut PgConnection, order: &Locked) -> Result<bool, sqlx::Error> {
    let request_id = order.request_id;
    let ended = sqlx::query_scalar!(
        "UPDATE price_differences SET status = 'cancelled' WHERE request_id = $1 AND status IN ('due', 'paid') RETURNING id",
        request_id
    )
    .fetch_optional(&mut *connection)
    .await?;
    let Some(id) = ended else { return Ok(false) };
    // Money that arrives for it later goes back too.
    payments::cancel_active(connection, request_id).await?;
    let Some(paid) = payments::refund_difference(&mut *connection, id).await? else { return Ok(false) };
    payouts::refund(&mut *connection, paid.id).await?;
    record_paid(connection, order, -paid.euros).await?;
    Ok(true)
}

/// The customer paid it. Call with the order locked, after recording the payment.
pub async fn set_paid(connection: &mut PgConnection, order: &Locked, id: Uuid, euros: Decimal) -> Result<(), sqlx::Error> {
    sqlx::query!("UPDATE price_differences SET status = 'paid' WHERE id = $1", id).execute(&mut *connection).await?;
    record_paid(connection, order, euros).await
}

/// A negative amount takes back what was recorded.
async fn record_paid(connection: &mut PgConnection, order: &Locked, euros: Decimal) -> Result<(), sqlx::Error> {
    let commission = share_of(euros, order.rates().commission_bps);
    let entries = [
        Entry::new(LedgerAccount::Customer, euros),
        Entry::of(LedgerAccount::Carrier, order.carrier_id, commission - euros),
        Entry::new(LedgerAccount::Commission, -commission),
    ];
    ledger::record(connection, order.request_id, &entries).await
}
