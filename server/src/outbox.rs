//! Reliable email: handlers store an email, and a scheduled task sends it and retries until it expires.

use crate::email::{Email, SendError};
use crate::error::ApiError;
use crate::fail;
use crate::observe::email_domain;
use crate::services::Services;
use common::dal::outbox::{self, NewEmail, QueuedEmail};
use std::time::{Duration, Instant};

/// Ends a run before its request times out. The next run continues.
const RUN_BUDGET: Duration = Duration::from_secs(30);
const LOCAL_POLL_INTERVAL: Duration = Duration::from_secs(1);
const DAY_MINS: i32 = 24 * 60;
const DECOY: &str = "decoy";

/// Call before answering, so that the email survives whatever happens to this instance.
pub async fn queue(services: &Services, email: &Email) -> Result<(), ApiError> {
    insert(
        services,
        &NewEmail {
            kind: &email.kind,
            recipient: &email.to,
            subject: &email.subject,
            body: &email.body,
            lifetime_mins: lifetime_mins(&email.kind),
        },
    )
    .await
}

/// Does the work of queueing without sending anything. A handler that must not reveal whether an
/// address has an account calls this when it has none, so that both take the same time.
pub async fn queue_decoy(services: &Services) -> Result<(), ApiError> {
    insert(
        services,
        &NewEmail {
            kind: DECOY,
            recipient: "",
            subject: "",
            body: "",
            lifetime_mins: 0,
        },
    )
    .await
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
        if expired.kind != DECOY {
            let email_domain = email_domain(&expired.recipient);
            tracing::error!(action = "outbox.expire", kind = expired.kind, email_domain, "email never sent");
        }
    }
    Ok(())
}

async fn deliver(services: &Services, queued: QueuedEmail) -> Result<(), sqlx::Error> {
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
