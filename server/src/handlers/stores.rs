use crate::error::{ApiError, JsonBody};
use crate::services::Services;
use crate::{audit, fail};
use axum::extract::Extension;
use axum::http::StatusCode;
use axum::routing::{get, put};
use axum::{Json, Router};
use common::dal::audit::NewAuditEntry;
use common::dal::stores;
use common::model::audit::AuditAction;
use common::model::auth::AuthUser;
use common::model::error::ErrorCode;
use common::model::store::Store;
use common::routes::PATH_STORES;

pub fn store_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route(PATH_STORES, get(all))
}

pub fn admin_store_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route(PATH_STORES, put(save))
}

async fn all(Extension(services): Extension<Services>) -> Result<Json<Vec<Store>>, ApiError> {
    let stores = stores::all(&services.pool).await.map_err(|error| fail!("stores.all", error))?;
    Ok(Json(stores))
}

async fn save(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, JsonBody(store): JsonBody<Store>) -> Result<StatusCode, ApiError> {
    let mut transaction = audit::begin(&services).await?;
    let saved = store.is_valid() && stores::save(&mut *transaction, &store).await.map_err(|error| fail!("stores.save", error))?;
    if !saved {
        return Err(ErrorCode::InvalidValue.into());
    }
    let entry = NewAuditEntry {
        detail: &format!("{} ({}), {}, active: {}", store.name, store.country, store.domain, store.active),
        ..NewAuditEntry::new(user.id, AuditAction::StoreSaved)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}
