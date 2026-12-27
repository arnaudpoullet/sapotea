//! Reliable email: handlers store an email, and a scheduled task sends it and retries until it expires.

use crate::email::{Email, SendError};
use crate::error::ApiError;
use crate::fail;
use crate::observe::email_domain;
use crate::services::Services;
use common::dal::outbox::{self, NewEmail, QueuedEmail};
use common::dal::users;
use std::time::{Duration, Instant};

/// Ends a run before its request times out. The next run continues.
const RUN_BUDGET: Duration = Duration::from_secs(30);
const LOCAL_POLL_INTERVAL: Duration = Duration::from_secs(1);
pub const DAY_MINS: i32 = 24 * 60;
const DECOY: &str = "decoy";

/// Call before answering, so that the email survives whatever happens to this instance.
pub async fn queue(services: &Services, email: &Email) -> Result<(), ApiError> {
    insert(services, &NewEmail::new(&email.kind, &email.to, &email.subject, &email.body, lifetime_mins(&email.kind))).await
}

/// Does the work of queueing without sending anything. A handler that must not reveal whether an
/// address has an account calls this when it has none, so that both take the same time.
pub async fn queue_decoy(services: &Services) -> Result<(), ApiError> {
    insert(services, &NewEmail::new(DECOY, "", "", "", 0)).await
}

async fn insert(services: &Services, email: &NewEmail<'_>) -> Result<(), ApiError> {
    outbox::queue(&services.pool, email).await.map_err(|error| fail!("outbox.queue", error))
}

/// A password reset link only lasts 15 minutes.
fn lifetime_mins(kind: &str) -> i32 {
    if kind == "password_reset" { 15 } else { DAY_MINS }
}

/// Development has no Cloud Scheduler.
pub async fn poll(services: Services) {
    loop {
        if let Err(error) = deliver_due(&services).await {
            tracing::error!(action = "outbox.poll", %error, retryable = true, "could not read the outbox");
        }
        tokio::time::sleep(LOCAL_POLL_INTERVAL).await;
    }
}

pub async fn deliver_due(services: &Services) -> Result<(), sqlx::Error> {
    let start = Instant::now();
    while start.elapsed() < RUN_BUDGET {
        let Some(email) = outbox::claim(&services.pool).await? else {
            break;
        };
        deliver(services, email).await?;
    }
    for expired in outbox::take_expired(&services.pool).await? {
        if expired.kind != DECOY && !expired.on_whatsapp {
            let email_domain = email_domain(&expired.recipient);
            tracing::error!(action = "outbox.expire", kind = expired.kind, email_domain, "email never sent");
        }
    }
    Ok(())
}

/// Sends a notification on WhatsApp instead, if the user has a verified number at this moment.
async fn sent_on_whatsapp(services: &Services, queued: &QueuedEmail) -> Result<bool, sqlx::Error> {
    let (Some(whatsapp), Some(template), Some(user_id)) = (&services.whatsapp, &queued.template, queued.user_id) else {
        return Ok(false);
    };
    let (Some(phone), true) = users::phone(&services.pool, user_id).await? else {
        return Ok(false);
    };
    match whatsapp.send_template(&phone, template, queued.locale, &queued.parameters, queued.id).await {
        Ok(message_id) => {
            tracing::info!(kind = queued.kind, attempt = queued.attempts, "WhatsApp message accepted");
            outbox::wait_for_report(&services.pool, queued.id, &message_id).await?;
            Ok(true)
        }
        Err(error) => {
            // Without the URL, which holds an id of ours.
            let error = error.without_url();
            tracing::error!(action = "outbox.whatsapp", kind = queued.kind, %error, "WhatsApp message refused: sending the email");
            outbox::refused(&services.pool, queued.id).await?;
            Ok(false)
        }
    }
}

async fn deliver(services: &Services, queued: QueuedEmail) -> Result<(), sqlx::Error> {
    if sent_on_whatsapp(services, &queued).await? {
        return Ok(());
    }
    let QueuedEmail { id, attempts: attempt, .. } = queued;
    let email = Email {
        kind: queued.kind.into(),
        to: queued.recipient,
        subject: queued.subject,
        body: queued.body,
    };
    let kind = email.kind.clone();
    let domain = email_domain(&email.to).to_owned();
    match services.mailer.send(email).await {
        Ok(()) => tracing::info!(%kind, email_domain = domain, attempt, "email sent"),
        Err(SendError { retryable, reason }) => {
            tracing::error!(action = "outbox.send", %kind, email_domain = domain, attempt, retryable, reason, "email not sent");
            if retryable {
                return Ok(());
            }
        }
    }
    outbox::delete(&services.pool, id).await
}
