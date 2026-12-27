use crate::error::{ApiError, JsonBody};
use crate::services::Services;
use crate::{audit, fail};
use axum::extract::Extension;
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use common::dal::audit::NewAuditEntry;
use common::dal::settings;
use common::model::audit::AuditAction;
use common::model::auth::AuthUser;
use common::model::error::ErrorCode;
use common::model::settings::Settings;
use common::routes::PATH_SETTINGS;

pub fn settings_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route(PATH_SETTINGS, get(read).put(change))
}

async fn read(Extension(services): Extension<Services>) -> Result<Json<Settings>, ApiError> {
    let settings = settings::get(&services.pool).await.map_err(|error| fail!("settings.read", error))?;
    Ok(Json(settings))
}

async fn change(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, JsonBody(request): JsonBody<Settings>) -> Result<StatusCode, ApiError> {
    if !request.is_valid() {
        return Err(ErrorCode::InvalidValue.into());
    }
    let mut transaction = audit::begin(&services).await?;
    let before = settings::get(&mut *transaction).await.map_err(|error| fail!("settings.change.read", error))?;
    settings::set(&mut *transaction, &request).await.map_err(|error| fail!("settings.change", error))?;
    let changes = differences(&before, &request);
    let entry = NewAuditEntry {
        detail: &changes,
        ..NewAuditEntry::new(user.id, AuditAction::SettingsChanged)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn differences(before: &Settings, after: &Settings) -> String {
    let pairs = before.fields().into_iter().zip(after.fields());
    let changes: Vec<String> = pairs
        .filter(|((_, old), (_, new))| old != new)
        .map(|((name, old), (_, new))| format!("{name}: {old} -> {new}"))
        .collect();
    changes.join(", ")
}
