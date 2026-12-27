use crate::error::ApiError;
use crate::fail;
use crate::services::Services;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Extension, Query};
use axum::routing::get;
use axum::{Json, Router};
use common::dal::audit;
use common::model::audit::AuditEntry;
use common::model::error::ErrorCode;
use common::routes::PATH_AUDIT;
use serde::Deserialize;
use uuid::Uuid;

const PAGE_SIZE: i64 = 50;
const MAX_PAGE: i64 = 100_000;

#[derive(Deserialize)]
struct Filter {
    #[serde(default)]
    page: i64,
    organisation_id: Option<Uuid>,
}

pub fn audit_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route(PATH_AUDIT, get(list))
}

async fn list(Extension(services): Extension<Services>, filter: Result<Query<Filter>, QueryRejection>) -> Result<Json<Vec<AuditEntry>>, ApiError> {
    let Query(filter) = filter.map_err(|_| ErrorCode::InvalidRequest)?;
    let entries = audit::list(&services.pool, filter.organisation_id, filter.page.clamp(0, MAX_PAGE), PAGE_SIZE)
        .await
        .map_err(|error| fail!("audit.list", error))?;
    Ok(Json(entries))
}
