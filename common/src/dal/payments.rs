//! What customers pay. Lock in this order: the request, the customer, the shopper, the payment, the offers.
//! The customer and the shopper only while the request is open.

use super::ledger::{self, Entry};
use super::{offers, users};
use crate::model::enums::{DifferenceStatus, LedgerAccount, PaymentProvider, PaymentStatus, RequestStatus};
use crate::model::payment::{AdminPayment, OwnPayment};
use crate::model::phone::Phone;
use rust_decimal::{Decimal, RoundingStrategy};
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

const EURO_DECIMALS: u32 = 2;

/// A payment that is still possible.
pub struct Active {
    pub id: Uuid,
    pub option_id: Uuid,
    pub provider: PaymentProvider,
    pub status: PaymentStatus,
}

/// Call with the request locked.
pub async fn lock_active(connection: &mut PgConnection, request_id: Uuid) -> Result<Option<Active>, sqlx::Error> {
    sqlx::query_as!(
        Active,
        r#"SELECT id, option_id, provider AS "provider: PaymentProvider", status AS "status: PaymentStatus"
           FROM payments WHERE request_id = $1 AND status IN ('started', 'declared') FOR UPDATE"#,
        request_id
    )
    .fetch_optional(connection)
    .await
}

pub async fn create(executor: impl PgExecutor<'_>, id: Uuid, request_id: Uuid, option_id: Uuid, difference_id: Option<Uuid>, provider: PaymentProvider) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO payments (id, request_id, option_id, difference_id, provider, status) VALUES ($1, $2, $3, $4, $5, 'started')",
        id,
        request_id,
        option_id,
        difference_id,
        provider as PaymentProvider,
    )
    .execute(executor)
    .await?;
    Ok(())
}

/// What a heavier parcel costs more.
pub struct OfDifference {
    pub id: Uuid,
    pub status: DifferenceStatus,
}

/// A payment, with what it is for.
pub struct Payment {
    pub id: Uuid,
    pub request_id: Uuid,
    pub option_id: Uuid,
    pub offer_id: Uuid,
    /// Otherwise it is for the offer.
    pub difference: Option<OfDifference>,
    pub shopper_id: Uuid,
    pub customer_id: Uuid,
    /// The request's.
    pub reference: String,
    pub product: String,
    pub request_status: RequestStatus,
    pub status: PaymentStatus,
    pub provider: PaymentProvider,
    /// Whether the customer says they paid.
    pub declared: bool,
    pub total: Decimal,
    pub total_euros: Decimal,
    pub currency: String,
    pub decimals: i16,
    pub per_euro: Decimal,
}

impl Payment {
    pub fn decimals(&self) -> u32 {
        u32::from(self.decimals.unsigned_abs())
    }

    fn euros(&self, amount: Decimal) -> Decimal {
        if amount == self.total {
            self.total_euros
        } else {
            (amount / self.per_euro).round_dp_with_strategy(EURO_DECIMALS, RoundingStrategy::MidpointAwayFromZero)
        }
    }
}

/// Locks a payment and everything that decides what becomes of it.
pub async fn lock(connection: &mut PgConnection, id: Uuid) -> Result<Option<Payment>, sqlx::Error> {
    let request = sqlx::query!(
        r#"SELECT r.customer_id, r.status AS "status: RequestStatus", o.shopper_id
           FROM requests r JOIN payments p ON p.request_id = r.id JOIN offer_options x ON x.id = p.option_id JOIN offers o ON o.id = x.offer_id
           WHERE p.id = $1 FOR UPDATE OF r"#,
        id
    )
    .fetch_optional(&mut *connection)
    .await?;
    let Some(request) = request else { return Ok(None) };
    // Later, whoever stops the shopper locks them first and the request next.
    if request.status == RequestStatus::Open {
        users::lock_standing(&mut *connection, request.customer_id).await?;
        offers::lock_shopper(connection, request.shopper_id).await?;
    }
    let row = sqlx::query!(
        r#"SELECT p.id, p.request_id, p.option_id, x.offer_id, p.difference_id, d.status AS "difference_status?: DifferenceStatus", o.shopper_id, r.customer_id, r.reference, r.product, r.status AS "request_status: RequestStatus",
                  p.status AS "status: PaymentStatus", p.provider AS "provider: PaymentProvider", p.declared_at IS NOT NULL AS "declared!",
                  coalesce(d.amount, x.total) AS "total!", coalesce(d.euros, x.total_euros) AS "total_euros!", x.currency, c.decimals, x.per_euro
           FROM payments p
           JOIN requests r ON r.id = p.request_id
           JOIN offer_options x ON x.id = p.option_id
           JOIN offers o ON o.id = x.offer_id
           JOIN currencies c ON c.code = x.currency
           LEFT JOIN price_differences d ON d.id = p.difference_id
           WHERE p.id = $1 FOR UPDATE OF p"#,
        id
    )
    .fetch_optional(connection)
    .await?;
    Ok(row.map(|row| Payment {
        id: row.id,
        request_id: row.request_id,
        option_id: row.option_id,
        offer_id: row.offer_id,
        difference: row.difference_id.zip(row.difference_status).map(|(id, status)| OfDifference { id, status }),
        shopper_id: row.shopper_id,
        customer_id: row.customer_id,
        reference: row.reference,
        product: row.product,
        request_status: row.request_status,
        status: row.status,
        provider: row.provider,
        declared: row.declared,
        total: row.total,
        total_euros: row.total_euros,
        currency: row.currency,
        decimals: row.decimals,
        per_euro: row.per_euro,
    }))
}

/// The customer says they paid, perhaps again after an admin found nothing. The offer waits for an
/// admin, unless it is gone. So does a price difference, unless it changed. Call with the payment locked.
pub async fn declare(connection: &mut PgConnection, payment: &Payment, payer_phone: &Phone) -> Result<(), sqlx::Error> {
    let is_free = lock_active(connection, payment.request_id).await?.is_none_or(|active| active.id == payment.id);
    let may_wait = is_free && matches!(payment.status, PaymentStatus::Started | PaymentStatus::Rejected);
    let waits = may_wait
        && match &payment.difference {
            Some(difference) => difference.status == DifferenceStatus::Due,
            None => payment.request_status == RequestStatus::Open && offers::reserve(connection, payment.offer_id).await?,
        };
    let status = if waits { PaymentStatus::Declared } else { PaymentStatus::Cancelled };
    sqlx::query!(
        "UPDATE payments SET status = $2, declared_at = now(), payer_phone = $3 WHERE id = $1",
        payment.id,
        status as PaymentStatus,
        payer_phone.as_str(),
    )
    .execute(connection)
    .await?;
    Ok(())
}

/// Whether money that was sent at this time accepts the offer. Call with the payment locked.
pub async fn is_in_time(executor: impl PgExecutor<'_>, id: Uuid, paid_at: i64) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM payments p
               JOIN served_offer_options v ON v.id = p.option_id
               JOIN offer_options x ON x.id = p.option_id
               JOIN offers o ON o.id = x.offer_id
               JOIN shoppers s ON s.organisation_id = o.shopper_id
               JOIN requests r ON r.id = p.request_id
               JOIN users u ON u.id = r.customer_id
               WHERE p.id = $1 AND r.status = 'open' AND p.status IN ('started', 'declared', 'rejected')
                 AND o.status IN ('live', 'reserved', 'expired') AND o.expires_at >= to_timestamp($2::bigint)
                 AND s.status = 'approved' AND u.suspended_at IS NULL
           ) AS "in_time!""#,
        id,
        paid_at,
    )
    .fetch_one(executor)
    .await
}

pub struct Received<'a> {
    pub amount: Decimal,
    /// Unix time in seconds.
    pub paid_at: i64,
    pub reference: &'a str,
}

/// Stores that the money arrived. Call with the payment locked. Returns `false`, and changes nothing,
/// if this transaction already belongs to a payment.
pub async fn receive(connection: &mut PgConnection, payment: &Payment, received: &Received<'_>, accepted: bool) -> Result<bool, sqlx::Error> {
    // Waits for whoever is entering the same transaction for another payment.
    sqlx::query!("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))", received.reference)
        .fetch_one(&mut *connection)
        .await?;
    let known = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM payments WHERE provider = $1 AND provider_reference = $2) AS "known!""#,
        payment.provider as PaymentProvider,
        received.reference,
    )
    .fetch_one(&mut *connection)
    .await?;
    if known {
        return Ok(false);
    }
    let status = if accepted { PaymentStatus::Accepted } else { PaymentStatus::Refunded };
    let euros = payment.euros(received.amount);
    sqlx::query!(
        "UPDATE payments SET status = $2, received = $3, received_euros = $4, paid_at = to_timestamp($5::bigint), provider_reference = $6 WHERE id = $1",
        payment.id,
        status as PaymentStatus,
        received.amount,
        euros,
        received.paid_at,
        received.reference,
    )
    .execute(&mut *connection)
    .await?;
    let entries = [Entry::new(LedgerAccount::Cash, euros), Entry::new(LedgerAccount::Customer, -euros)];
    ledger::record(connection, payment.request_id, &entries).await?;
    Ok(true)
}

/// Whether this option, or this price difference, already got this transaction.
pub async fn has_transaction(executor: impl PgExecutor<'_>, payment: &Payment, reference: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM payments WHERE provider = $1 AND provider_reference = $2 AND option_id = $3 AND difference_id IS NOT DISTINCT FROM $4) AS "known!""#,
        payment.provider as PaymentProvider,
        reference,
        payment.option_id,
        payment.difference.as_ref().map(|difference| difference.id),
    )
    .fetch_one(executor)
    .await
}

/// A payment of its own for money that came after the first, so that it can go back.
pub async fn create_extra(executor: impl PgExecutor<'_>, payment: Payment) -> Result<Payment, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query!(
        "INSERT INTO payments (id, request_id, option_id, difference_id, provider, status, payer_phone)
         SELECT $1, request_id, option_id, difference_id, provider, 'cancelled', payer_phone FROM payments WHERE id = $2",
        id,
        payment.id,
    )
    .execute(executor)
    .await?;
    Ok(Payment {
        id,
        status: PaymentStatus::Cancelled,
        declared: false,
        ..payment
    })
}

/// Ends what the customer could still pay. Money that comes anyway goes back. Call with the request locked.
pub async fn cancel_active(connection: &mut PgConnection, request_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!("UPDATE payments SET status = 'cancelled' WHERE request_id = $1 AND status IN ('started', 'declared')", request_id)
        .execute(connection)
        .await?;
    Ok(())
}

/// Like `cancel_active`, for every open request of a customer who is being suspended. Their offers wait no more.
pub async fn cancel_of_customer(connection: &mut PgConnection, customer_id: Uuid) -> Result<(), sqlx::Error> {
    let requests = sqlx::query_scalar!(
        "UPDATE payments p SET status = 'cancelled' FROM requests r
         WHERE r.id = p.request_id AND r.customer_id = $1 AND p.status IN ('started', 'declared') RETURNING p.request_id",
        customer_id
    )
    .fetch_all(&mut *connection)
    .await?;
    for request_id in requests {
        offers::release(&mut *connection, request_id).await?;
    }
    Ok(())
}

pub struct Paid {
    pub id: Uuid,
    pub euros: Decimal,
}

/// The payment that settled this price difference, if any, which now goes back.
pub async fn refund_difference(executor: impl PgExecutor<'_>, difference_id: Uuid) -> Result<Option<Paid>, sqlx::Error> {
    sqlx::query_as!(
        Paid,
        r#"UPDATE payments SET status = 'refunded' WHERE difference_id = $1 AND status = 'accepted' RETURNING id, received_euros AS "euros!""#,
        difference_id
    )
    .fetch_optional(executor)
    .await
}

/// No money was found. Call with the payment locked.
pub async fn reject(executor: impl PgExecutor<'_>, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!("UPDATE payments SET status = 'rejected' WHERE id = $1", id).execute(executor).await?;
    Ok(())
}

/// For the offer: the payment that counts, else the last one.
pub async fn of_request(executor: impl PgExecutor<'_>, request_id: Uuid) -> Result<Option<OwnPayment>, sqlx::Error> {
    last(executor, request_id, false, false).await
}

/// Like `of_request`, for the price difference that counts.
pub async fn of_difference(executor: impl PgExecutor<'_>, request_id: Uuid) -> Result<Option<OwnPayment>, sqlx::Error> {
    last(executor, request_id, true, false).await
}

/// Like `of_difference`, for one that a correction cancelled.
pub async fn of_cancelled_difference(executor: impl PgExecutor<'_>, request_id: Uuid) -> Result<Option<OwnPayment>, sqlx::Error> {
    last(executor, request_id, true, true).await
}

async fn last(executor: impl PgExecutor<'_>, request_id: Uuid, of_difference: bool, is_cancelled: bool) -> Result<Option<OwnPayment>, sqlx::Error> {
    sqlx::query_as!(
        OwnPayment,
        r#"SELECT p.id, p.status AS "status: PaymentStatus", p.option_id,
                  p.provider = 'manual' AND (p.status IN ('started', 'rejected') OR (p.status = 'cancelled' AND p.declared_at IS NULL)) AS "declarable!",
                  EXISTS (SELECT 1 FROM payouts o WHERE o.payment_id = p.id AND o.status = 'sent') AS "refund_sent!"
           FROM payments p LEFT JOIN price_differences d ON d.id = p.difference_id
           WHERE p.request_id = $1 AND (p.difference_id IS NOT NULL) = $2 AND (d.status IS NOT DISTINCT FROM 'cancelled') = $3
           ORDER BY p.status = 'accepted' DESC, greatest(p.created_at, p.declared_at) DESC, p.id LIMIT 1"#,
        request_id,
        of_difference,
        is_cancelled,
    )
    .fetch_optional(executor)
    .await
}

/// Transfers that an admin must look for come first, the oldest first. Then the others, the newest first.
/// `search` is a part of the request's reference.
pub async fn for_admin(executor: impl PgExecutor<'_>, search: &str, page: i64, page_size: i64) -> Result<Vec<AdminPayment>, sqlx::Error> {
    sqlx::query_as!(
        AdminPayment,
        r#"SELECT p.id, p.request_id, r.reference, u.first_name || ' ' || u.last_name AS "customer!", p.status AS "status: PaymentStatus",
                  p.difference_id IS NOT NULL AS "is_difference!", coalesce(d.amount, x.total) AS "total!", x.currency, p.payer_phone AS "payer_phone: Phone", extract(epoch FROM p.created_at)::bigint AS "created_at!",
                  extract(epoch FROM p.declared_at)::bigint AS declared_at, p.received, p.provider_reference
           FROM payments p JOIN requests r ON r.id = p.request_id JOIN users u ON u.id = r.customer_id JOIN offer_options x ON x.id = p.option_id
           LEFT JOIN price_differences d ON d.id = p.difference_id
           WHERE position(upper($1) IN r.reference) > 0
           ORDER BY CASE WHEN p.status = 'declared' OR (p.status = 'cancelled' AND p.declared_at IS NOT NULL) THEN p.declared_at END NULLS LAST,
                    p.created_at DESC, p.id
           LIMIT $2 OFFSET $3"#,
        search,
        page_size,
        page * page_size,
    )
    .fetch_all(executor)
    .await
}
