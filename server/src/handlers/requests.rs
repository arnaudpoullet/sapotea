use crate::auth::middleware::require_user;
use crate::error::{ApiError, Ids, JsonBody, Params};
use crate::handlers::offers;
use crate::notifications::{self, Notification};
use crate::services::Services;
use crate::{codes, fail};
use axum::extract::Extension;
use axum::http::StatusCode;
use axum::middleware::from_fn;
use axum::routing::{get, post};
use axum::{Json, Router};
use common::dal::offers::{Accepted, Due};
use common::dal::{self, carriers, requests, stores};
use common::model::auth::AuthUser;
use common::model::enums::RequestStatus;
use common::model::error::ErrorCode;
use common::model::places::is_country_code;
use common::model::request::{AdminRequest, AdminRequestDetail, Destination, DestinationOption, NewRequest, Request, RequestHistory};
use common::routes::{PATH_DESTINATIONS, PATH_REQUEST, PATH_REQUEST_ACCEPTANCE, PATH_REQUEST_CANCELLATION, PATH_REQUEST_OFFERS, PATH_REQUEST_RESUBMISSION, PATH_REQUESTS};
use serde::Deserialize;
use sqlx::{PgConnection, Postgres, Transaction};
use std::time::{Duration, Instant};
use uuid::Uuid;

const REFERENCE_PREFIX: &str = "SPT-";
const REFERENCE_LENGTH: usize = 6;
const PAGE_SIZE: i64 = 50;
/// Keeps the offset from overflowing.
const MAX_PAGE: i64 = 1_000_000;
/// Ends a run before its request times out. The next run continues.
const RUN_BUDGET: Duration = Duration::from_secs(30);
const LOCAL_POLL_INTERVAL: Duration = Duration::from_secs(30);

pub fn request_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    let own = Router::new()
        .route(PATH_REQUESTS, get(list).post(create))
        .route(PATH_REQUEST, get(find))
        .route(PATH_REQUEST_OFFERS, get(offers::received))
        .route(PATH_REQUEST_ACCEPTANCE, post(offers::accept))
        .route(PATH_REQUEST_CANCELLATION, post(cancel))
        .route(PATH_REQUEST_RESUBMISSION, post(resubmit))
        .layer(from_fn(require_user));
    Router::new().route(PATH_DESTINATIONS, get(destinations)).merge(own)
}

pub fn admin_request_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route(PATH_REQUESTS, get(list_all)).route(PATH_REQUEST, get(detail))
}

#[derive(Deserialize)]
struct Filter {
    status: Option<RequestStatus>,
    #[serde(default)]
    page: i64,
}

async fn list_all(Extension(services): Extension<Services>, Params(Filter { status, page }): Params<Filter>) -> Result<Json<Vec<AdminRequest>>, ApiError> {
    let list = requests::for_admin(&services.pool, status, page.clamp(0, MAX_PAGE), PAGE_SIZE)
        .await
        .map_err(|error| fail!("requests.list_all", error))?;
    Ok(Json(list))
}

async fn detail(Extension(services): Extension<Services>, Ids(request_id): Ids<Uuid>) -> Result<Json<AdminRequestDetail>, ApiError> {
    let mut transaction = begin(&services).await?;
    let detail = requests::detail_for_admin(&mut transaction, request_id)
        .await
        .map_err(|error| fail!("requests.detail", error, %request_id))?;
    Ok(Json(detail.ok_or(ErrorCode::NotFound)?))
}

/// Expires what nobody can accept any more, and tells the customers. Safe to run twice at once:
/// each request is locked, and its notification is stored with its new status.
pub async fn expire_due(services: &Services) -> Result<(), ApiError> {
    let start = Instant::now();
    while start.elapsed() < RUN_BUDGET {
        let mut transaction = begin(services).await?;
        let due = dal::offers::expire_next(&mut transaction).await.map_err(|error| fail!("requests.expire", error))?;
        let Some(Due { id, customer_id, product }) = due else {
            break;
        };
        let notification = Notification::RequestExpired { request_id: id, product };
        notifications::queue(services, &mut transaction, customer_id, &notification).await?;
        commit(transaction).await?;
    }
    Ok(())
}

/// Development has no Cloud Scheduler.
pub async fn poll(services: Services) {
    loop {
        // Already logged.
        let _ = expire_due(&services).await;
        tokio::time::sleep(LOCAL_POLL_INTERVAL).await;
    }
}

#[derive(Deserialize)]
struct From {
    /// The country of the store.
    origin: String,
}

async fn destinations(Extension(services): Extension<Services>, Params(From { origin }): Params<From>) -> Result<Json<Vec<DestinationOption>>, ApiError> {
    if !is_country_code(&origin) {
        return Err(ErrorCode::InvalidValue.into());
    }
    let destinations = carriers::destinations(&services.pool, &origin).await.map_err(|error| fail!("requests.destinations", error))?;
    Ok(Json(destinations))
}

async fn list(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>) -> Result<Json<Vec<Request>>, ApiError> {
    let list = requests::of_customer(&services.pool, user.id).await.map_err(|error| fail!("requests.list", error))?;
    Ok(Json(list))
}

async fn find(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, Ids(request_id): Ids<Uuid>) -> Result<Json<RequestHistory>, ApiError> {
    let request = requests::find(&services.pool, user.id, request_id)
        .await
        .map_err(|error| fail!("requests.find", error, %request_id))?
        .ok_or(ErrorCode::NotFound)?;
    let events = requests::events(&services.pool, request_id).await.map_err(|error| fail!("requests.find.events", error, %request_id))?;
    Ok(Json(RequestHistory { request, events }))
}

pub async fn begin(services: &Services) -> Result<Transaction<'static, Postgres>, ApiError> {
    services.pool.begin().await.map_err(|error| fail!("requests.begin", error))
}

pub async fn commit(transaction: Transaction<'static, Postgres>) -> Result<(), ApiError> {
    transaction.commit().await.map_err(|error| fail!("requests.commit", error))
}

/// The city it goes to, if an active carrier with prices delivers there in that way.
async fn served_city(connection: &mut PgConnection, origin: &str, destination: &Destination) -> Result<Option<Uuid>, ApiError> {
    let options = carriers::destinations(connection, origin).await.map_err(|error| fail!("requests.served_city", error))?;
    Ok(options.iter().find(|option| option.serves(destination)).map(|option| option.city.id))
}

/// Checks a request and opens it.
async fn open(connection: &mut PgConnection, user: &AuthUser, request: &NewRequest) -> Result<Uuid, ApiError> {
    if user.phone.is_none() {
        return Err(ErrorCode::PhoneRequired.into());
    }
    let store = stores::find_active(&mut *connection, request.store_id).await.map_err(|error| fail!("requests.open.store", error))?;
    let store = store.filter(|_| request.is_valid()).ok_or(ErrorCode::InvalidValue)?;
    if !store.sells(&request.url) {
        return Err(ErrorCode::InvalidUrl.into());
    }
    let city_id = served_city(connection, &store.country, &request.destination).await?.ok_or(ErrorCode::InvalidValue)?;
    let has_room = requests::has_room(connection, user.id).await.map_err(|error| fail!("requests.open.room", error))?;
    if !has_room {
        return Err(ErrorCode::TooManyOpenRequests.into());
    }
    let id = Uuid::new_v4();
    loop {
        let reference = format!("{REFERENCE_PREFIX}{}", codes::random::<REFERENCE_LENGTH>());
        let created = requests::create(connection, id, user.id, &reference, city_id, request)
            .await
            .map_err(|error| fail!("requests.open", error))?;
        if created {
            return Ok(id);
        }
    }
}

async fn create(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, JsonBody(request): JsonBody<NewRequest>) -> Result<(StatusCode, Json<Uuid>), ApiError> {
    let mut transaction = begin(&services).await?;
    let id = open(&mut transaction, &user, &request).await?;
    commit(transaction).await?;
    Ok((StatusCode::CREATED, Json(id)))
}

pub async fn lock(connection: &mut PgConnection, user: &AuthUser, request_id: Uuid) -> Result<RequestStatus, ApiError> {
    let status = requests::lock(connection, user.id, request_id).await.map_err(|error| fail!("requests.lock", error, %request_id))?;
    Ok(status.ok_or(ErrorCode::NotFound)?)
}

/// Possible until the customer pays.
async fn cancel(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, Ids(request_id): Ids<Uuid>) -> Result<StatusCode, ApiError> {
    let mut transaction = begin(&services).await?;
    let status = lock(&mut transaction, &user, request_id).await?;
    if !matches!(status, RequestStatus::Open | RequestStatus::AwaitingPayment) {
        return Err(ErrorCode::Outdated.into());
    }
    cancel_locked(&services, &mut transaction, request_id, user.id).await?;
    commit(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Call with the request locked. Tells the shopper whose offer was accepted, if any.
pub async fn cancel_locked(services: &Services, connection: &mut PgConnection, request_id: Uuid, actor_id: Uuid) -> Result<(), ApiError> {
    requests::set_status(connection, request_id, RequestStatus::Cancelled, Some(actor_id))
        .await
        .map_err(|error| fail!("requests.cancel", error, %request_id))?;
    let accepted = dal::offers::cancel_all(connection, request_id)
        .await
        .map_err(|error| fail!("requests.cancel.offers", error, %request_id))?;
    if let Some(Accepted { shopper_id, product }) = accepted {
        notifications::queue_for_shopper(services, connection, shopper_id, &Notification::OfferCancelled { shopper_id, product }).await?;
    }
    Ok(())
}

/// Asks again for the same thing. A repeated click leads to the same new request.
async fn resubmit(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, Ids(request_id): Ids<Uuid>) -> Result<(StatusCode, Json<Uuid>), ApiError> {
    let mut transaction = begin(&services).await?;
    if lock(&mut transaction, &user, request_id).await? != RequestStatus::Expired {
        return Err(ErrorCode::Outdated.into());
    }
    let expired = requests::find(&mut *transaction, user.id, request_id)
        .await
        .map_err(|error| fail!("requests.resubmit", error, %request_id))?
        .ok_or(ErrorCode::NotFound)?;
    if let Some(id) = expired.resubmitted_as {
        return Ok((StatusCode::CREATED, Json(id)));
    }
    let id = open(&mut transaction, &user, &expired.details).await?;
    requests::set_resubmitted(&mut *transaction, request_id, id)
        .await
        .map_err(|error| fail!("requests.resubmit.link", error, %request_id))?;
    commit(transaction).await?;
    Ok((StatusCode::CREATED, Json(id)))
}
