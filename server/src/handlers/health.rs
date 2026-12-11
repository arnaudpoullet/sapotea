use axum::routing::get;
use axum::{Json, Router};
use common::model::health::{HealthResponse, HealthStatus};
use common::routes::PATH_HEALTH;

pub fn health_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route(PATH_HEALTH, get(health))
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse { status: HealthStatus::Ok })
}
