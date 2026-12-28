use crate::model::enums::{DeliveryMode, RequestStatus};
use crate::model::phone::Phone;
use crate::model::request::{Address, AdminRequest, AdminRequestDetail, Destination, FlagCount, NewRequest, OpenRequest, Position, Request, RequestEvent, RequestFlag};
use sqlx::{PgConnection, PgExecutor};
use strum::IntoEnumIterator;
use uuid::Uuid;

struct Row {
    id: Uuid,
    reference: String,
    status: RequestStatus,
    status_since: i64,
    open_until: i64,
    created_at: i64,
    store_id: Uuid,
    store: String,
    url: String,
    product: String,
    variant: String,
    quantity: i32,
    city_id: Uuid,
    city: String,
    pickup_point_id: Option<Uuid>,
    pickup_point: Option<String>,
    resubmitted_as: Option<Uuid>,
    district: Option<String>,
    description: Option<String>,
    landmarks: Option<String>,
    latitude_e6: Option<i32>,
    longitude_e6: Option<i32>,
    phone: Option<Phone>,
}

impl TryFrom<Row> for Request {
    type Error = sqlx::Error;

    fn try_from(row: Row) -> Result<Self, sqlx::Error> {
        let destination = match (row.pickup_point_id, row.district, row.description, row.landmarks, row.phone) {
            (Some(id), ..) => Destination::PickupPoint(id),
            (None, Some(district), Some(description), Some(landmarks), Some(phone)) => Destination::Home(Address {
                city_id: row.city_id,
                district,
                description,
                landmarks,
                position: row.latitude_e6.zip(row.longitude_e6).map(|(latitude_e6, longitude_e6)| Position { latitude_e6, longitude_e6 }),
                phone,
            }),
            // A constraint of the table forbids it.
            _ => return Err(sqlx::Error::Decode("a request has no destination".into())),
        };
        Ok(Self {
            id: row.id,
            reference: row.reference,
            status: row.status,
            status_since: row.status_since,
            open_until: row.open_until,
            created_at: row.created_at,
            store: row.store,
            city: row.city,
            pickup_point: row.pickup_point,
            resubmitted_as: row.resubmitted_as,
            details: NewRequest {
                store_id: row.store_id,
                url: row.url,
                product: row.product,
                variant: row.variant,
                quantity: row.quantity,
                destination,
            },
        })
    }
}

/// Requests of one customer or of all, or only one of them. Newest first.
async fn select(executor: impl PgExecutor<'_>, customer_id: Option<Uuid>, id: Option<Uuid>) -> Result<Vec<Request>, sqlx::Error> {
    let rows = sqlx::query_as!(
        Row,
        r#"SELECT r.id, r.reference, r.status AS "status: RequestStatus", extract(epoch FROM r.status_since)::bigint AS "status_since!",
                  extract(epoch FROM r.open_until)::bigint AS "open_until!", extract(epoch FROM r.created_at)::bigint AS "created_at!",
                  r.store_id, s.name AS store, r.url, r.product, r.variant, r.quantity, r.city_id, c.name AS city,
                  r.pickup_point_id, p.name AS "pickup_point?", r.resubmitted_as, r.district, r.description, r.landmarks, r.latitude_e6, r.longitude_e6,
                  r.phone AS "phone: Phone"
           FROM requests r
           JOIN stores s ON s.id = r.store_id
           JOIN cities c ON c.id = r.city_id
           LEFT JOIN sites p ON p.id = r.pickup_point_id
           WHERE ($1::uuid IS NULL OR r.customer_id = $1) AND ($2::uuid IS NULL OR r.id = $2)
           ORDER BY r.created_at DESC, r.id"#,
        customer_id,
        id,
    )
    .fetch_all(executor)
    .await?;
    rows.into_iter().map(Request::try_from).collect()
}

pub async fn of_customer(executor: impl PgExecutor<'_>, customer_id: Uuid) -> Result<Vec<Request>, sqlx::Error> {
    select(executor, Some(customer_id), None).await
}

/// `None` also when it belongs to someone else.
pub async fn find(executor: impl PgExecutor<'_>, customer_id: Uuid, id: Uuid) -> Result<Option<Request>, sqlx::Error> {
    Ok(select(executor, Some(customer_id), Some(id)).await?.pop())
}

/// Oldest first.
pub async fn events(executor: impl PgExecutor<'_>, request_id: Uuid) -> Result<Vec<RequestEvent>, sqlx::Error> {
    sqlx::query_as!(
        RequestEvent,
        r#"SELECT status AS "status: RequestStatus", extract(epoch FROM created_at)::bigint AS "at!"
           FROM request_events WHERE request_id = $1 ORDER BY created_at, id"#,
        request_id
    )
    .fetch_all(executor)
    .await
}

/// Whether the customer may open another request. Until the transaction ends, they cannot open one
/// elsewhere.
pub async fn has_room(connection: &mut PgConnection, customer_id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query!("SELECT id FROM users WHERE id = $1 FOR NO KEY UPDATE", customer_id)
        .fetch_optional(&mut *connection)
        .await?;
    sqlx::query_scalar!(
        r#"SELECT (SELECT count(*) FROM requests WHERE customer_id = $1 AND status = 'open') < max_open_requests AS "has_room!" FROM settings"#,
        customer_id
    )
    .fetch_one(connection)
    .await
}

/// The caller has checked that a carrier delivers there. The reference is the route, then `code`: "FRSN-7K2M9Q".
/// Returns `false` if the code is taken.
pub async fn create(connection: &mut PgConnection, id: Uuid, customer_id: Uuid, code: &str, city_id: Uuid, request: &NewRequest) -> Result<bool, sqlx::Error> {
    let (address, pickup_point_id) = match &request.destination {
        Destination::Home(address) => (Some(address), None),
        Destination::PickupPoint(id) => (None, Some(*id)),
    };
    let position = address.and_then(|address| address.position);
    let result = sqlx::query!(
        "INSERT INTO requests (id, reference, customer_id, store_id, url, product, variant, quantity, delivery_mode, city_id, pickup_point_id,
                               district, description, landmarks, latitude_e6, longitude_e6, phone, status, open_until)
         SELECT $1, s.country || c.country || '-' || $2::text, $3, s.id, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, 'open', now() + make_interval(hours => request_open_hours)
         FROM settings, stores s, cities c
         WHERE s.id = $4 AND c.id = $10
         ON CONFLICT DO NOTHING",
        id,
        code,
        customer_id,
        request.store_id,
        request.url,
        request.product.trim(),
        request.variant.trim(),
        request.quantity,
        request.destination.mode() as DeliveryMode,
        city_id,
        pickup_point_id,
        address.map(|address| address.district.trim()),
        address.map(|address| address.description.trim()),
        address.map(|address| address.landmarks.trim()),
        position.map(|position| position.latitude_e6),
        position.map(|position| position.longitude_e6),
        address.map(|address| address.phone.as_str()),
    )
    .execute(&mut *connection)
    .await?;
    if result.rows_affected() == 0 {
        return Ok(false);
    }
    record(connection, id, RequestStatus::Open, Some(customer_id)).await?;
    Ok(true)
}

/// Locks a request of this customer until the transaction ends, and returns its status.
pub async fn lock(connection: &mut PgConnection, customer_id: Uuid, id: Uuid) -> Result<Option<RequestStatus>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT status AS "status: RequestStatus" FROM requests WHERE id = $1 AND customer_id = $2 FOR UPDATE"#,
        id,
        customer_id
    )
    .fetch_optional(connection)
    .await
}

/// Call with the expired request locked.
pub async fn set_resubmitted(executor: impl PgExecutor<'_>, id: Uuid, resubmitted_as: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!("UPDATE requests SET resubmitted_as = $2 WHERE id = $1", id, resubmitted_as).execute(executor).await?;
    Ok(())
}

/// Call with the request locked.
pub async fn set_status(connection: &mut PgConnection, id: Uuid, status: RequestStatus, actor_id: Option<Uuid>) -> Result<(), sqlx::Error> {
    sqlx::query!("UPDATE requests SET status = $2, status_since = now() WHERE id = $1", id, status as RequestStatus)
        .execute(&mut *connection)
        .await?;
    record(connection, id, status, actor_id).await
}

/// The customer paid this option. Call with the request locked.
pub async fn set_paid(connection: &mut PgConnection, id: Uuid, option_id: Uuid, actor_id: Option<Uuid>) -> Result<(), sqlx::Error> {
    sqlx::query!("UPDATE requests SET status = 'paid', status_since = now(), accepted_option_id = $2 WHERE id = $1", id, option_id)
        .execute(&mut *connection)
        .await?;
    record(connection, id, RequestStatus::Paid, actor_id).await
}

async fn record(connection: &mut PgConnection, request_id: Uuid, status: RequestStatus, actor_id: Option<Uuid>) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO request_events (id, request_id, status, actor_id) VALUES ($1, $2, $3, $4)",
        Uuid::new_v4(),
        request_id,
        status as RequestStatus,
        actor_id,
    )
    .execute(connection)
    .await?;
    Ok(())
}

/// The longest in their status first. Pages start at 0.
pub async fn for_admin(executor: impl PgExecutor<'_>, status: Option<RequestStatus>, flag: Option<RequestFlag>, page: i64, page_size: i64) -> Result<Vec<AdminRequest>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"SELECT r.id, r.reference, r.status AS "status: RequestStatus", extract(epoch FROM r.status_since)::bigint AS "status_since!", r.product,
                  s.name AS store, c.name AS city, u.first_name || ' ' || u.last_name AS "customer!",
                  (SELECT count(*) FROM offers o WHERE o.request_id = r.id AND o.status = 'live' AND o.expires_at > now()) AS "live_offers!",
                  f.flag AS "flag?"
           FROM requests r JOIN stores s ON s.id = r.store_id JOIN cities c ON c.id = r.city_id JOIN users u ON u.id = r.customer_id
           LEFT JOIN flagged_requests f ON f.request_id = r.id
           WHERE ($1::request_status IS NULL OR r.status = $1) AND ($2::text IS NULL OR f.flag = $2)
           ORDER BY r.status_since, r.id LIMIT $3 OFFSET $4"#,
        status as Option<RequestStatus>,
        flag.as_ref().map(AsRef::<str>::as_ref),
        page_size,
        page * page_size,
    )
    .fetch_all(executor)
    .await?;
    let requests = rows.into_iter().map(|row| AdminRequest {
        id: row.id,
        reference: row.reference,
        status: row.status,
        status_since: row.status_since,
        product: row.product,
        store: row.store,
        city: row.city,
        customer: row.customer,
        live_offers: row.live_offers,
        flag: row.flag.and_then(|flag| flag.parse().ok()),
    });
    Ok(requests.collect())
}

/// How many requests have each flag.
pub async fn flags(executor: impl PgExecutor<'_>) -> Result<Vec<FlagCount>, sqlx::Error> {
    let rows = sqlx::query!(r#"SELECT flag AS "flag!", count(*) AS "count!" FROM flagged_requests GROUP BY flag"#)
        .fetch_all(executor)
        .await?;
    let count = |flag: RequestFlag| rows.iter().find(|row| row.flag == flag.as_ref()).map_or(0, |row| row.count);
    Ok(RequestFlag::iter().map(|flag| FlagCount { flag, count: count(flag) }).collect())
}

pub async fn detail_for_admin(connection: &mut PgConnection, id: Uuid) -> Result<Option<AdminRequestDetail>, sqlx::Error> {
    let Some(request) = select(&mut *connection, None, Some(id)).await?.pop() else {
        return Ok(None);
    };
    let customer = sqlx::query!(
        r#"SELECT u.first_name || ' ' || u.last_name AS "name!", u.email, u.phone AS "phone: Phone", r.accepted_option_id,
                  u.id, u.suspended_at IS NOT NULL AS "suspended!"
           FROM requests r JOIN users u ON u.id = r.customer_id WHERE r.id = $1"#,
        id
    )
    .fetch_one(&mut *connection)
    .await?;
    let order = super::orders::for_admin(&mut *connection, id).await?;
    Ok(Some(AdminRequestDetail {
        request,
        customer: customer.name,
        customer_email: customer.email,
        customer_phone: customer.phone,
        customer_id: customer.id,
        customer_suspended: customer.suspended,
        events: events(&mut *connection, id).await?,
        offers: super::offers::for_admin(connection, id).await?,
        accepted_option_id: customer.accepted_option_id,
        order,
    }))
}

pub struct OpenFilter {
    pub store_id: Option<Uuid>,
    pub country: Option<String>,
}

/// What a shopper may make an offer for: not the requests of their own members, nor of someone
/// whose account is suspended, nor those that wait for a payment to be checked. The most urgent first.
pub async fn open(executor: impl PgExecutor<'_>, shopper_id: Uuid, filter: &OpenFilter) -> Result<Vec<OpenRequest>, sqlx::Error> {
    sqlx::query_as!(
        OpenRequest,
        r#"SELECT r.id, r.store_id, s.name AS store, s.country, r.url, r.product, r.variant, r.quantity, c.name AS city,
                  r.delivery_mode AS "delivery_mode: DeliveryMode", extract(epoch FROM r.open_until)::bigint AS "open_until!",
                  EXISTS (SELECT 1 FROM offers o WHERE o.request_id = r.id AND o.shopper_id = $1 AND o.status = 'live' AND o.expires_at > now()) AS "offered!"
           FROM requests r JOIN stores s ON s.id = r.store_id JOIN cities c ON c.id = r.city_id JOIN users u ON u.id = r.customer_id
           WHERE r.status = 'open' AND r.open_until > now() AND u.suspended_at IS NULL
             AND NOT EXISTS (SELECT 1 FROM offers o WHERE o.request_id = r.id AND o.status = 'reserved')
             AND NOT EXISTS (SELECT 1 FROM memberships m WHERE m.organisation_id = $1 AND m.user_id = r.customer_id)
             AND ($2::uuid IS NULL OR r.store_id = $2) AND ($3::text IS NULL OR s.country = $3)
           ORDER BY r.open_until, r.id"#,
        shopper_id,
        filter.store_id,
        filter.country,
    )
    .fetch_all(executor)
    .await
}
