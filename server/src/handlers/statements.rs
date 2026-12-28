//! What we owe carriers each month, and an admin's word that it was paid.

use crate::auth::middleware::require_permission;
use crate::error::{ApiError, Ids, JsonBody};
use crate::services::Services;
use crate::{audit, fail};
use axum::extract::Extension;
use axum::http::StatusCode;
use axum::middleware::from_fn_with_state;
use axum::routing::{get, post};
use axum::{Json, Router};
use common::dal::audit::NewAuditEntry;
use common::dal::statements;
use common::model::access::Permission;
use common::model::audit::AuditAction;
use common::model::auth::AuthUser;
use common::model::error::ErrorCode;
use common::model::organisation::Membership;
use common::model::payment::is_valid_reference;
use common::model::statement::{CarrierStatement, Statement, StatementPaid};
use common::routes::{PATH_STATEMENT_PAYMENT, PATH_STATEMENTS};
use uuid::Uuid;

/// Nested in an organisation, behind `require_member`.
pub fn statement_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route(PATH_STATEMENTS, get(own)).layer(from_fn_with_state(Permission::StatementsView, require_permission))
}

pub fn admin_statement_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route(PATH_STATEMENTS, get(all)).route(PATH_STATEMENT_PAYMENT, post(pay))
}

async fn own(Extension(services): Extension<Services>, Extension(membership): Extension<Membership>) -> Result<Json<Vec<Statement>>, ApiError> {
    let list = statements::list(&services.pool, Some(membership.organisation_id))
        .await
        .map_err(|error| fail!("statements.own", error))?;
    Ok(Json(list.into_iter().map(|one| one.statement).collect()))
}

async fn all(Extension(services): Extension<Services>) -> Result<Json<Vec<CarrierStatement>>, ApiError> {
    let list = statements::list(&services.pool, None).await.map_err(|error| fail!("statements.all", error))?;
    Ok(Json(list))
}

async fn pay(
    Extension(services): Extension<Services>,
    Extension(admin): Extension<AuthUser>,
    Ids(organisation_id): Ids<Uuid>,
    JsonBody(paid): JsonBody<StatementPaid>,
) -> Result<StatusCode, ApiError> {
    if !is_valid_reference(&paid.transaction) || paid.month.contains('\0') {
        return Err(ErrorCode::InvalidValue.into());
    }
    let mut transaction = audit::begin(&services).await?;
    let is_paid = statements::pay(&mut transaction, organisation_id, &paid, admin.id)
        .await
        .map_err(|error| fail!("statements.pay", error, %organisation_id))?;
    if !is_paid {
        return Err(ErrorCode::Outdated.into());
    }
    let entry = NewAuditEntry {
        organisation_id: Some(organisation_id),
        detail: &paid.month,
        ..NewAuditEntry::new(admin.id, AuditAction::StatementPaid)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}
