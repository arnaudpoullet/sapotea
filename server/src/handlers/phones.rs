use crate::error::{ApiError, JsonBody};
use crate::services::Services;
use crate::{audit, fail};
use axum::Router;
use axum::extract::Extension;
use axum::http::StatusCode;
use axum::routing::post;
use common::dal::audit::NewAuditEntry;
use common::dal::users;
use common::model::audit::AuditAction;
use common::model::auth::{AuthUser, UpdatePhoneRequest};
use common::model::error::ErrorCode;
use common::model::phone::Phone;
use common::routes::PATH_PHONE_RELEASE;

pub fn admin_phone_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route(PATH_PHONE_RELEASE, post(release))
}

/// For a number that has changed hands, or that was verified for the wrong account.
async fn release(Extension(services): Extension<Services>, Extension(user): Extension<AuthUser>, JsonBody(request): JsonBody<UpdatePhoneRequest>) -> Result<StatusCode, ApiError> {
    let phone = Phone::parse(&request.phone).ok_or(ErrorCode::InvalidPhone)?;
    let mut transaction = audit::begin(&services).await?;
    let released = users::release_phone(&mut *transaction, &phone).await.map_err(|error| fail!("phones.release", error))?;
    let entry = NewAuditEntry {
        subject_id: Some(released.ok_or(ErrorCode::NotFound)?),
        ..NewAuditEntry::new(user.id, AuditAction::PhoneReleased)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}
