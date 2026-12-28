//! What Meta tells us about WhatsApp, and payment providers about payments, and tracking
//! providers about parcels.

use crate::error::{ApiError, Ids};
use crate::handlers::payments::collect;
use crate::handlers::tracking;
use crate::payments::WebhookError;
use crate::services::Services;
use crate::whatsapp::{Incoming, Notification, Report, WhatsApp, find_code};
use crate::{audit, email, fail, outbox, ratelimit};
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Extension, Query};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use common::dal::audit::NewAuditEntry;
use common::dal::outbox as queue;
use common::dal::phone_verifications::{self, Outcome};
use common::model::audit::AuditAction;
use common::model::enums::PaymentProvider;
use common::model::error::ErrorCode;
use common::model::phone::Phone;
use common::routes::{PATH_PAYMENT_WEBHOOK, PATH_TRACKING_WEBHOOK, PATH_WHATSAPP};
use rust_i18n::t;
use serde::Deserialize;

const SIGNATURE: &str = "x-hub-signature-256";
/// An emoji on a message, and WhatsApp's own notices.
const NOT_FOR_SUPPORT: [&str; 2] = ["reaction", "system"];

pub fn webhook_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route(PATH_WHATSAPP, get(subscribe).post(receive))
        .route(PATH_PAYMENT_WEBHOOK, post(payments))
        .route(PATH_TRACKING_WEBHOOK, post(tracking::receive))
}

async fn payments(Extension(services): Extension<Services>, Ids(provider): Ids<PaymentProvider>, headers: HeaderMap, body: Bytes) -> Result<StatusCode, ApiError> {
    receive_payments(&services, provider, &headers, &body).await?;
    Ok(StatusCode::OK)
}

/// An error makes the provider send it again, so only a failure of ours is one.
pub async fn receive_payments(services: &Services, provider: PaymentProvider, headers: &HeaderMap, body: &[u8]) -> Result<(), ApiError> {
    let payments = services.payments.as_deref().filter(|payments| payments.provider() == provider).ok_or(ErrorCode::NotFound)?;
    let collected = match payments.read_webhook(headers, body) {
        Ok(collected) => collected,
        Err(WebhookError::Forged) => return Err(ErrorCode::Unauthorized.into()),
        Err(WebhookError::Unreadable) => {
            tracing::error!(action = "payments.receive", provider = provider.as_ref(), "cannot read a provider's notification");
            return Ok(());
        }
    };
    for payment in &collected {
        collect(services, provider, payment).await?;
    }
    Ok(())
}

#[derive(Deserialize)]
struct Subscription {
    #[serde(rename = "hub.mode", default)]
    mode: String,
    #[serde(rename = "hub.verify_token", default)]
    verify_token: String,
    #[serde(rename = "hub.challenge", default)]
    challenge: String,
}

/// Meta calls this once, when someone registers the webhook.
async fn subscribe(Extension(services): Extension<Services>, Query(request): Query<Subscription>) -> Result<String, ApiError> {
    let whatsapp = services.whatsapp.as_ref().ok_or(ErrorCode::NotFound)?;
    if request.mode == "subscribe" && whatsapp.accepts_verify_token(&request.verify_token) {
        Ok(request.challenge)
    } else {
        Err(ErrorCode::Forbidden.into())
    }
}

/// Answers 200 to whatever Meta signed, or it would send it again.
async fn receive(Extension(services): Extension<Services>, headers: HeaderMap, body: Bytes) -> Result<StatusCode, ApiError> {
    let whatsapp = services.whatsapp.as_ref().ok_or(ErrorCode::NotFound)?;
    let signature = headers.get(SIGNATURE).and_then(|value| value.to_str().ok()).unwrap_or_default();
    if !whatsapp.accepts_signature(&body, signature) {
        return Err(ErrorCode::Unauthorized.into());
    }
    let Ok(notification) = serde_json::from_slice::<Notification>(&body) else {
        // Without the parser's message, which can quote the user's.
        tracing::warn!(action = "whatsapp.receive", "cannot read a notification");
        return Ok(StatusCode::OK);
    };
    for message in notification.messages() {
        match (message.text.and_then(find_code), &message.sender) {
            (Some(code), Some(sender)) => verify(&services, whatsapp, sender, code).await?,
            (Some(_), None) => {}
            (None, _) => forward(&services, whatsapp, &message).await?,
        }
    }
    for report in notification.reports() {
        follow(&services, report).await?;
    }
    Ok(StatusCode::OK)
}

/// A message that did not arrive becomes an email.
async fn follow(services: &Services, report: &Report) -> Result<(), ApiError> {
    let ours = report.ours.as_ref().and_then(|id| id.parse().ok());
    match report.status.as_str() {
        "failed" => {
            let failed = queue::fall_back(&services.pool, Some(&report.id), ours).await.map_err(|error| fail!("whatsapp.follow.failed", error))?;
            if failed {
                tracing::warn!(action = "whatsapp.follow", "a WhatsApp message failed: sending the email");
            }
        }
        "delivered" | "read" | "played" => queue::delivered(&services.pool, &report.id, ours).await.map_err(|error| fail!("whatsapp.follow.delivered", error))?,
        _ => {}
    }
    Ok(())
}

/// Emails support what someone wrote. Nobody would read it otherwise.
async fn forward(services: &Services, whatsapp: &WhatsApp, message: &Incoming<'_>) -> Result<(), ApiError> {
    let Some(support) = whatsapp.support_email() else {
        return Ok(());
    };
    if NOT_FOR_SUPPORT.contains(&message.kind) {
        return Ok(());
    }
    if !ratelimit::allows_forwarding(services, message.sender_key).await? {
        tracing::warn!(action = "whatsapp.forward", "a sender wrote too much: a message was not forwarded");
        return Ok(());
    }
    outbox::queue(services, &email::whatsapp_message(support, message)).await
}

async fn verify(services: &Services, whatsapp: &WhatsApp, sender: &Phone, code: &str) -> Result<(), ApiError> {
    let mut transaction = audit::begin(services).await?;
    let attempt = phone_verifications::complete(&mut transaction, code, sender).await.map_err(|error| fail!("whatsapp.verify", error))?;
    let Some(attempt) = attempt else {
        return Ok(());
    };
    let locale = attempt.locale.as_ref();
    let text = match attempt.outcome {
        Outcome::Verified => {
            audit::commit(transaction, &NewAuditEntry::new(attempt.user_id, AuditAction::PhoneVerified)).await?;
            // Names the account, in case someone was tricked into verifying their number for another's.
            t!("phone_verification.verified", locale = locale, email = attempt.email)
        }
        Outcome::OtherNumber => t!("phone_verification.other_number", locale = locale),
        Outcome::Taken => t!("phone_verification.taken", locale = locale),
    };
    let offers_help = attempt.outcome != Outcome::OtherNumber && whatsapp.support_email().is_some();
    let text = if offers_help {
        format!("{text} {}", t!("phone_verification.not_yours", locale = locale))
    } else {
        text.into()
    };
    // The account page also shows whether the number is verified.
    if let Err(error) = whatsapp.reply(sender, &text).await {
        tracing::error!(action = "whatsapp.reply", %error, "cannot send a WhatsApp reply");
    }
    Ok(())
}
