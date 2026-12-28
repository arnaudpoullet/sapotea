//! Lets an admin pretend that money or a parcel arrived. Only in a test environment: in production, the
//! routes that act answer 404.

use crate::auth::token::now_secs;
use crate::error::{ApiError, Ids, JsonBody};
use crate::handlers::payments::{find, settle};
use crate::handlers::tracking::apply;
use crate::services::Services;
use crate::tracking::{Found, Tracking};
use crate::{audit, fail};
use axum::extract::Extension;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use common::dal::audit::NewAuditEntry;
use common::dal::payments::Received;
use common::dal::trackers;
use common::model::audit::AuditAction;
use common::model::auth::AuthUser;
use common::model::enums::{InboundStatus, TrackingProvider};
use common::model::error::ErrorCode;
use common::model::payment::is_payable;
use common::model::testing::{TestPayment, Testing};
use common::routes::{PATH_TEST_PAYMENT, PATH_TEST_TRACKING, PATH_TESTING};
use uuid::Uuid;

pub fn admin_testing_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route(PATH_TESTING, get(tools)).route(PATH_TEST_PAYMENT, post(pay)).route(PATH_TEST_TRACKING, post(track))
}

pub fn available(services: &Services) -> Testing {
    let can_pretend = services.tracking.as_deref().is_some_and(Tracking::can_pretend);
    Testing {
        payments: services.is_test,
        tracking: services.is_test && can_pretend,
    }
}

async fn tools(Extension(services): Extension<Services>) -> Json<Testing> {
    Json(available(&services))
}

/// Goes through the same steps as real money.
async fn pay(
    Extension(services): Extension<Services>,
    Extension(admin): Extension<AuthUser>,
    Ids(payment_id): Ids<Uuid>,
    JsonBody(TestPayment { amount }): JsonBody<TestPayment>,
) -> Result<StatusCode, ApiError> {
    if !available(&services).payments {
        return Err(ErrorCode::NotFound.into());
    }
    let mut transaction = audit::begin(&services).await?;
    let payment = find(&mut transaction, payment_id).await?;
    if !is_payable(amount, payment.decimals()) {
        return Err(ErrorCode::InvalidValue.into());
    }
    let reference = format!("TEST-{}", Uuid::new_v4().simple());
    let received = Received {
        amount,
        paid_at: i64::try_from(now_secs()).unwrap_or(i64::MAX),
        reference: &reference,
    };
    let (customer_id, request_reference) = (payment.customer_id, payment.reference.clone());
    settle(&services, &mut transaction, payment, &received, Some(admin.id)).await?;
    let entry = NewAuditEntry {
        subject_id: Some(customer_id),
        detail: &request_reference,
        ..NewAuditEntry::new(admin.id, AuditAction::PaymentReceived)
    };
    audit::commit(transaction, &entry).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// What the delivery company would say.
async fn track(Extension(services): Extension<Services>, Ids(request_id): Ids<Uuid>, JsonBody(status): JsonBody<InboundStatus>) -> Result<StatusCode, ApiError> {
    let tracking = services.tracking.as_deref().filter(|_| available(&services).tracking).ok_or(ErrorCode::NotFound)?;
    let followed = trackers::of_request(&services.pool, request_id).await.map_err(|error| fail!("testing.track", error, %request_id))?;
    // A parcel that a real provider follows is left alone.
    let followed = followed.filter(|followed| followed.provider == TrackingProvider::Stub).ok_or(ErrorCode::Outdated)?;
    let found = Found {
        provider_id: followed.provider_id,
        status,
    };
    tracking.pretend(&found);
    apply(&services, TrackingProvider::Stub, &found).await?;
    Ok(StatusCode::NO_CONTENT)
}
