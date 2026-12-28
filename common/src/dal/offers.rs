use crate::model::enums::{DeliveryMode, OfferStatus, RequestStatus, TransportMode};
use crate::model::offer::{NewOffer, OfferOption, OwnOffer, ReceivedOffer};
use crate::model::places::{Currency, EURO};
use crate::model::pricing::{Quote, RateCardDetails};
use crate::model::request::AdminOffer;
use rust_decimal::Decimal;
use sqlx::types::Json;
use sqlx::{PgConnection, PgExecutor};
use std::collections::HashMap;
use uuid::Uuid;

/// What making an offer needs to know about the request.
pub struct Target {
    pub customer_id: Uuid,
    pub product: String,
    pub quantity: i32,
    /// Whether it still takes offers.
    pub open: bool,
    /// Where the store is.
    pub origin: String,
    pub destination: String,
    pub city_id: Uuid,
    pub delivery_mode: DeliveryMode,
    pub pickup_point_id: Option<Uuid>,
    pub currency: Currency,
}

/// Locks the request until the transaction ends. Every change to an offer does this first, so
/// that two of them never cross.
pub async fn lock_target(connection: &mut PgConnection, request_id: Uuid) -> Result<Option<Target>, sqlx::Error> {
    sqlx::query!("SELECT id FROM requests WHERE id = $1 FOR UPDATE", request_id).fetch_optional(&mut *connection).await?;
    // A statement of its own: it must see what happened while the lock was awaited.
    let row = sqlx::query!(
        r#"SELECT r.customer_id, r.product, r.quantity, r.status = 'open' AND r.open_until > now() AND u.suspended_at IS NULL
                      AND NOT EXISTS (SELECT 1 FROM offers o WHERE o.request_id = r.id AND o.status = 'reserved') AS "open!", s.country AS origin, c.country AS destination, r.city_id,
                  r.delivery_mode AS "delivery_mode: DeliveryMode", r.pickup_point_id, m.code, m.decimals, m.per_euro, m.min_difference
           FROM requests r
           JOIN users u ON u.id = r.customer_id
           JOIN stores s ON s.id = r.store_id
           JOIN cities c ON c.id = r.city_id
           JOIN countries d ON d.code = c.country
           JOIN currencies m ON m.code = d.currency
           WHERE r.id = $1"#,
        request_id
    )
    .fetch_optional(connection)
    .await?;
    Ok(row.map(|row| Target {
        customer_id: row.customer_id,
        product: row.product,
        quantity: row.quantity,
        open: row.open,
        origin: row.origin,
        destination: row.destination,
        city_id: row.city_id,
        delivery_mode: row.delivery_mode,
        pickup_point_id: row.pickup_point_id,
        currency: Currency {
            code: row.code,
            decimals: row.decimals,
            per_euro: row.per_euro,
            min_difference: row.min_difference,
        },
    }))
}

/// Whether this member may make an offer for the request now. Call with the request locked. Keeps the
/// shopper and their members as they are until the transaction ends.
pub async fn may_offer(connection: &mut PgConnection, request_id: Uuid, shopper_id: Uuid, member_id: Uuid) -> Result<bool, sqlx::Error> {
    lock_shopper(connection, shopper_id).await?;
    // A statement of its own: it must see what happened while the lock was awaited.
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM shoppers s JOIN memberships m ON m.organisation_id = s.organisation_id JOIN users u ON u.id = m.user_id
               WHERE s.organisation_id = $2 AND s.status = 'approved' AND u.id = $3 AND u.suspended_at IS NULL
           ) AND NOT EXISTS (
               SELECT 1 FROM requests r JOIN memberships m ON m.user_id = r.customer_id WHERE r.id = $1 AND m.organisation_id = $2
           ) AS "allowed!""#,
        request_id,
        shopper_id,
        member_id,
    )
    .fetch_one(connection)
    .await
}

/// Waits for whoever is suspending the shopper, or makes them wait for us. Always after the request.
pub(super) async fn lock_shopper(connection: &mut PgConnection, shopper_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!("SELECT organisation_id FROM shoppers WHERE organisation_id = $1 FOR SHARE", shopper_id)
        .fetch_optional(connection)
        .await?;
    Ok(())
}

/// Call with the request locked. Returns `false` if the shopper already has a live offer for it.
pub async fn create(connection: &mut PgConnection, id: Uuid, request_id: Uuid, shopper_id: Uuid, created_by: Uuid, offer: &NewOffer) -> Result<bool, sqlx::Error> {
    sqlx::query!(
        "UPDATE offers SET status = 'expired' WHERE request_id = $1 AND shopper_id = $2 AND status = 'live' AND expires_at <= now()",
        request_id,
        shopper_id
    )
    .execute(&mut *connection)
    .await?;
    let result = sqlx::query!(
        "INSERT INTO offers (id, request_id, shopper_id, created_by, status, currency, price, item_price, goods_type_id, package_size_id, weight_g, expires_at)
         SELECT $1, $2, $3, $4, 'live', $5, $6, $7, $8, $9, $10, now() + make_interval(hours => offer_valid_hours) FROM settings
         ON CONFLICT (request_id, shopper_id) WHERE status IN ('live', 'reserved') DO NOTHING",
        id,
        request_id,
        shopper_id,
        created_by,
        EURO,
        offer.price,
        offer.item_price,
        offer.goods_type_id,
        offer.package_size_id,
        offer.weight_g,
    )
    .execute(connection)
    .await?;
    Ok(result.rows_affected() == 1)
}

pub struct NewOption<'a> {
    pub organisation_id: Uuid,
    pub mode: TransportMode,
    pub rate_card_id: Uuid,
    pub rate_card_version: i32,
    /// Kept, because an admin may change the card before the parcel is weighed.
    pub rate_card: &'a RateCardDetails,
    pub quote: &'a Quote,
    pub total_euros: Decimal,
    pub total: Decimal,
    pub currency: &'a Currency,
    pub lead_days_min: i32,
    pub lead_days_max: i32,
}

pub async fn add_option(executor: impl PgExecutor<'_>, offer_id: Uuid, option: &NewOption<'_>) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO offer_options (id, offer_id, organisation_id, mode, rate_card_id, rate_card_version, rule_position, chargeable_g, base, surcharge,
                                    total_euros, currency, per_euro, total, lead_days_min, lead_days_max, rate_card)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17)",
        Uuid::new_v4(),
        offer_id,
        option.organisation_id,
        option.mode as TransportMode,
        option.rate_card_id,
        option.rate_card_version,
        option.quote.rule as i32,
        option.quote.chargeable_g,
        option.quote.base,
        option.quote.surcharge,
        option.total_euros,
        option.currency.code,
        option.currency.per_euro,
        option.total,
        option.lead_days_min,
        option.lead_days_max,
        Json(option.rate_card) as _,
    )
    .execute(executor)
    .await?;
    Ok(())
}

/// The options of every offer for a request, by offer. Preferred carriers come first, then lower prices.
/// `valid_only` leaves out carriers that stopped, or no longer deliver there, except for the option
/// that the customer has paid, or says they have.
async fn options(executor: impl PgExecutor<'_>, request_id: Uuid, valid_only: bool) -> Result<HashMap<Uuid, Vec<OfferOption>>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"SELECT p.offer_id, p.id, g.name AS carrier, g.preferred, p.mode AS "mode: TransportMode", p.total_euros, p.total, p.currency,
                  p.lead_days_min, p.lead_days_max
           FROM offer_options p JOIN offers o ON o.id = p.offer_id JOIN organisations g ON g.id = p.organisation_id JOIN requests r ON r.id = o.request_id
           WHERE r.id = $1 AND (NOT $2 OR p.id = r.accepted_option_id OR p.id IN (SELECT v.id FROM served_offer_options v)
                                OR p.id IN (SELECT m.option_id FROM payments m WHERE m.request_id = r.id AND m.status = 'declared'))
           ORDER BY g.preferred DESC, p.total_euros, p.id"#,
        request_id,
        valid_only,
    )
    .fetch_all(executor)
    .await?;
    let mut options: HashMap<Uuid, Vec<OfferOption>> = HashMap::new();
    for row in rows {
        options.entry(row.offer_id).or_default().push(OfferOption {
            id: row.id,
            carrier: row.carrier,
            preferred: row.preferred,
            mode: row.mode,
            total_euros: row.total_euros,
            total: row.total,
            currency: row.currency,
            lead_days_min: row.lead_days_min,
            lead_days_max: row.lead_days_max,
        });
    }
    Ok(options)
}

/// What the customer may pay, has paid, or says they have. Oldest first.
pub async fn received(connection: &mut PgConnection, request_id: Uuid) -> Result<Vec<ReceivedOffer>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"SELECT o.id, g.name AS shopper, extract(epoch FROM o.expires_at)::bigint AS "expires_at!",
                  CASE o.status
                      WHEN 'accepted' THEN r.accepted_option_id
                      WHEN 'reserved' THEN (SELECT m.option_id FROM payments m WHERE m.request_id = r.id AND m.status = 'declared')
                  END AS accepted_option_id
           FROM offers o JOIN requests r ON r.id = o.request_id JOIN organisations g ON g.id = o.shopper_id JOIN shoppers s ON s.organisation_id = g.id
           WHERE o.request_id = $1
             AND (o.status IN ('accepted', 'reserved') OR (r.status = 'open' AND o.status = 'live' AND o.expires_at > now() AND s.status = 'approved'))
           ORDER BY o.created_at, o.id"#,
        request_id
    )
    .fetch_all(&mut *connection)
    .await?;
    let mut options = options(connection, request_id, true).await?;
    let offers = rows.into_iter().map(|row| ReceivedOffer {
        id: row.id,
        shopper: row.shopper,
        expires_at: row.expires_at,
        options: options.remove(&row.id).unwrap_or_default(),
        accepted_option_id: row.accepted_option_id,
    });
    // Every carrier of an offer may have stopped since.
    Ok(offers.filter(|offer| !offer.options.is_empty()).collect())
}

/// Whether the customer may start to pay this option now. Call with the request locked and open. Keeps
/// the shopper as they are until the transaction ends.
pub async fn is_payable(connection: &mut PgConnection, request_id: Uuid, option_id: Uuid) -> Result<bool, sqlx::Error> {
    let shopper_id = sqlx::query_scalar!("SELECT o.shopper_id FROM offers o JOIN offer_options p ON p.offer_id = o.id WHERE p.id = $1", option_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(shopper_id) = shopper_id else { return Ok(false) };
    lock_shopper(connection, shopper_id).await?;
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM served_offer_options v JOIN offer_options p ON p.id = v.id JOIN offers o ON o.id = p.offer_id JOIN shoppers s ON s.organisation_id = o.shopper_id
               WHERE v.id = $2 AND o.request_id = $1 AND o.status = 'live' AND o.expires_at > now() AND s.status = 'approved'
           ) AS "payable!""#,
        request_id,
        option_id,
    )
    .fetch_one(connection)
    .await
}

/// Keeps an offer while an admin looks for its payment, even if its time is over: the customer may have
/// paid before. An offer that the shopper made since then closes. Returns `false` if the offer is gone.
/// Call with the request locked and open.
pub async fn reserve(connection: &mut PgConnection, offer_id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query!(
        "UPDATE offers n SET status = 'closed' FROM offers o
         WHERE o.id = $1 AND o.status = 'expired' AND n.request_id = o.request_id AND n.shopper_id = o.shopper_id AND n.status = 'live'",
        offer_id
    )
    .execute(&mut *connection)
    .await?;
    let result = sqlx::query!("UPDATE offers SET status = 'reserved' WHERE id = $1 AND status IN ('live', 'expired')", offer_id)
        .execute(connection)
        .await?;
    Ok(result.rows_affected() == 1)
}

/// No payment was found for the offer that waited, if any. It can be paid again if its time is not over.
pub async fn release(executor: impl PgExecutor<'_>, request_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE offers SET status = CASE WHEN expires_at > now() THEN 'live' ELSE 'expired' END::offer_status WHERE request_id = $1 AND status = 'reserved'",
        request_id
    )
    .execute(executor)
    .await?;
    Ok(())
}

/// The customer paid: accepts the offer and closes the others. Call with the request locked and open.
pub async fn accept(connection: &mut PgConnection, request_id: Uuid, offer_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE offers SET status = 'closed' WHERE request_id = $1 AND id <> $2 AND status IN ('live', 'reserved')",
        request_id,
        offer_id
    )
    .execute(&mut *connection)
    .await?;
    sqlx::query!("UPDATE offers SET status = 'accepted' WHERE id = $1", offer_id).execute(connection).await?;
    Ok(())
}

/// A request whose customer says they paid an offer that is gone.
pub struct Lost {
    pub request_id: Uuid,
    pub customer_id: Uuid,
    pub product: String,
}

/// Withdraws every offer of a shopper who cannot work any more. Call in the transaction that stops them,
/// with the shopper locked. What customers say they paid still has to be checked, and given back.
pub async fn withdraw_all(connection: &mut PgConnection, shopper_id: Uuid) -> Result<Vec<Lost>, sqlx::Error> {
    let lost = sqlx::query_as!(
        Lost,
        "UPDATE payments m SET status = 'cancelled' FROM offer_options p, offers o, requests r
         WHERE p.id = m.option_id AND o.id = p.offer_id AND r.id = m.request_id AND o.shopper_id = $1 AND m.status = 'declared' AND m.difference_id IS NULL
         RETURNING r.id AS request_id, r.customer_id, r.product",
        shopper_id
    )
    .fetch_all(&mut *connection)
    .await?;
    sqlx::query!("UPDATE offers SET status = 'withdrawn' WHERE shopper_id = $1 AND status IN ('live', 'reserved')", shopper_id)
        .execute(connection)
        .await?;
    Ok(lost)
}

/// Call with the request locked, when it is cancelled.
pub async fn cancel_all(executor: impl PgExecutor<'_>, request_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!("UPDATE offers SET status = 'cancelled' WHERE request_id = $1 AND status IN ('live', 'reserved')", request_id)
        .execute(executor)
        .await?;
    Ok(())
}

/// The request that an offer of this shopper is for.
pub async fn request_of(executor: impl PgExecutor<'_>, offer_id: Uuid, shopper_id: Uuid) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!("SELECT request_id FROM offers WHERE id = $1 AND shopper_id = $2", offer_id, shopper_id)
        .fetch_optional(executor)
        .await
}

/// Call with the request locked. Returns `false` if the offer is no longer live.
pub async fn withdraw(executor: impl PgExecutor<'_>, offer_id: Uuid) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!("UPDATE offers SET status = 'withdrawn' WHERE id = $1 AND status = 'live'", offer_id)
        .execute(executor)
        .await?;
    Ok(result.rows_affected() == 1)
}

/// Newest first.
pub async fn of_shopper(executor: impl PgExecutor<'_>, shopper_id: Uuid) -> Result<Vec<OwnOffer>, sqlx::Error> {
    sqlx::query_as!(
        OwnOffer,
        r#"SELECT o.id, o.request_id, r.product, s.name AS store, r.quantity, o.price, o.item_price,
                  CASE WHEN o.status = 'live' AND o.expires_at <= now() THEN 'expired' ELSE o.status END AS "status!: OfferStatus",
                  extract(epoch FROM o.expires_at)::bigint AS "expires_at!"
           FROM offers o JOIN requests r ON r.id = o.request_id JOIN stores s ON s.id = r.store_id
           WHERE o.shopper_id = $1 ORDER BY o.created_at DESC, o.id"#,
        shopper_id
    )
    .fetch_all(executor)
    .await
}

/// Every offer a request ever had, newest first.
pub async fn for_admin(connection: &mut PgConnection, request_id: Uuid) -> Result<Vec<AdminOffer>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"SELECT o.id, g.name AS shopper, u.first_name || ' ' || u.last_name AS "made_by!", o.price, o.item_price, o.weight_g,
                  CASE WHEN o.status = 'live' AND o.expires_at <= now() THEN 'expired' ELSE o.status END AS "status!: OfferStatus",
                  extract(epoch FROM o.expires_at)::bigint AS "expires_at!"
           FROM offers o JOIN organisations g ON g.id = o.shopper_id JOIN users u ON u.id = o.created_by
           WHERE o.request_id = $1 ORDER BY o.created_at DESC, o.id"#,
        request_id
    )
    .fetch_all(&mut *connection)
    .await?;
    let mut options = options(connection, request_id, false).await?;
    let offers = rows.into_iter().map(|row| AdminOffer {
        id: row.id,
        shopper: row.shopper,
        made_by: row.made_by,
        status: row.status,
        price: row.price,
        item_price: row.item_price,
        weight_g: row.weight_g,
        expires_at: row.expires_at,
        options: options.remove(&row.id).unwrap_or_default(),
    });
    Ok(offers.collect())
}

/// A request that nobody can accept an offer for any more.
pub struct Due {
    pub id: Uuid,
    pub customer_id: Uuid,
    pub product: String,
}

/// Expires the next request that is past its time and has no live offer, unless another instance
/// has it. Returns `None` when nothing is left.
pub async fn expire_next(connection: &mut PgConnection) -> Result<Option<Due>, sqlx::Error> {
    let due = sqlx::query_as!(
        Due,
        "SELECT r.id, r.customer_id, r.product FROM requests r
         WHERE r.status = 'open' AND r.open_until <= now()
           AND NOT EXISTS (SELECT 1 FROM offers o WHERE o.request_id = r.id AND (o.status = 'reserved' OR (o.status = 'live' AND o.expires_at > now())))
         ORDER BY r.open_until, r.id LIMIT 1 FOR UPDATE SKIP LOCKED"
    )
    .fetch_optional(&mut *connection)
    .await?;
    let Some(due) = due else { return Ok(None) };
    // An offer may have been made just before the lock. The next run looks again.
    let answered = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM offers WHERE request_id = $1 AND (status = 'reserved' OR (status = 'live' AND expires_at > now()))) AS "answered!""#,
        due.id
    )
    .fetch_one(&mut *connection)
    .await?;
    if answered {
        return Ok(None);
    }
    sqlx::query!("UPDATE offers SET status = 'expired' WHERE request_id = $1 AND status = 'live'", due.id)
        .execute(&mut *connection)
        .await?;
    super::requests::set_status(connection, due.id, RequestStatus::Expired, None).await?;
    Ok(Some(due))
}
