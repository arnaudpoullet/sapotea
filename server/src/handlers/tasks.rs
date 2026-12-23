//! Work that Cloud Scheduler starts. On Cloud Run the server only has a CPU during a request, so
//! nothing may run in the background.

use crate::error::ApiError;
use crate::services::Services;
use crate::{fail, outbox};
use axum::Router;
use axum::extract::{Extension, Request};
use axum::http::StatusCode;
use axum::http::header::AUTHORIZATION;
use axum::middleware::{Next, from_fn};
use axum::response::Response;
use axum::routing::post;
use common::model::error::ErrorCode;
use common::routes::PATH_SEND_EMAILS;

pub fn task_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route(PATH_SEND_EMAILS, post(send_emails)).layer(from_fn(require_scheduler))
}

async fn require_scheduler(Extension(services): Extension<Services>, request: Request, next: Next) -> Result<Response, ApiError> {
    let token = request.headers().get(AUTHORIZATION).and_then(|value| value.to_str().ok()?.strip_prefix("Bearer "));
    let (Some(scheduler), Some(token)) = (&services.scheduler, token) else {
        return Err(ErrorCode::Unauthorized.into());
    };
    let accepted = scheduler.accepts(token).await.map_err(|error| fail!("tasks.fetch_google_keys", error))?;
    if accepted { Ok(next.run(request).await) } else { Err(ErrorCode::Unauthorized.into()) }
}

async fn send_emails(Extension(services): Extension<Services>) -> Result<StatusCode, ApiError> {
    outbox::deliver_due(&services).await.map_err(|error| fail!("tasks.send_emails", error))?;
    Ok(StatusCode::NO_CONTENT)
}
