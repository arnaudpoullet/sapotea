use crate::error::{ApiError, JsonBody};
use crate::services::Services;
use crate::{audit, fail};
use axum::extract::Extension;
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use common::dal::audit::NewAuditEntry;
use common::dal::places;
use common::model::audit::AuditAction;
use common::model::auth::AuthUser;
use common::model::error::ErrorCode;
use common::model::places::{Country, Currency, NewCity, Places};
use common::model::validation::is_valid_name;
use common::routes::{PATH_CITIES, PATH_COUNTRIES, PATH_CURRENCIES, PATH_PLACES};
use uuid::Uuid;

pub fn place_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route(PATH_PLACES, get(all))
}

pub fn admin_place_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route(PATH_CURRENCIES, put(save_currency))
        .route(PATH_COUNTRIES, put(save_country))
        .route(PATH_CITIES, post(add_city))
}

fn accepted(accepted: bool) -> Result<(), ApiError> {
    if accepted { Ok(()) } else { Err(ErrorCode::InvalidValue.into()) }
}

async fn all(Extension(services): Extension<Services>) -> Result<Json<Places>, ApiError> {
    let places = places::all(&services.pool).await.map_err(|error| fail!("places.all", error))?;
    Ok(Json(places))
}

async fn save_currency(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, JsonBody(request): JsonBody<Currency>) -> Result<StatusCode, ApiError> {
    accepted(request.is_valid())?;
    let mut transaction = audit::begin(&services).await?;
    let saved = places::save_currency(&mut *transaction, &request).await.map_err(|error| fail!("places.save_currency", error))?;
    accepted(saved)?;
    let entry = NewAuditEntry {
        detail: &format!("{}: {} micros per euro", request.code, request.per_euro_micros),
        ..NewAuditEntry::new(user.id, AuditAction::CurrencySaved)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn save_country(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, JsonBody(request): JsonBody<Country>) -> Result<StatusCode, ApiError> {
    accepted(request.is_valid())?;
    let mut transaction = audit::begin(&services).await?;
    let saved = places::save_country(&mut transaction, &request).await.map_err(|error| fail!("places.save_country", error))?;
    accepted(saved)?;
    let Country {
        code, currency, origin, destination, ..
    } = &request;
    let entry = NewAuditEntry {
        detail: &format!("{code}: {currency}, origin: {origin}, destination: {destination}"),
        ..NewAuditEntry::new(user.id, AuditAction::CountrySaved)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn add_city(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, JsonBody(request): JsonBody<NewCity>) -> Result<StatusCode, ApiError> {
    accepted(is_valid_name(&request.name))?;
    let id = Uuid::new_v4();
    let mut transaction = audit::begin(&services).await?;
    let added = places::add_city(&mut *transaction, id, &request).await.map_err(|error| fail!("places.add_city", error))?;
    accepted(added)?;
    let entry = NewAuditEntry {
        subject_id: Some(id),
        detail: &format!("{} ({})", request.name.trim(), request.country),
        ..NewAuditEntry::new(user.id, AuditAction::CityAdded)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::CREATED)
}
