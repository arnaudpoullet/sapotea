//! Emails waiting to be sent. Instances share the work, and the database clock decides what is due.

use crate::model::enums::Locale;
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

pub struct NewEmail<'a> {
    pub kind: &'a str,
    pub recipient: &'a str,
    pub subject: &'a str,
    pub body: &'a str,
    pub lifetime_mins: i32,
    /// For a notification, whom it is for.
    pub user_id: Option<Uuid>,
    /// The WhatsApp message that may replace the email.
    pub template: Option<&'a str>,
    pub parameters: &'a [String],
    pub locale: Locale,
}

impl<'a> NewEmail<'a> {
    /// One that is never sent any other way.
    pub fn new(kind: &'a str, recipient: &'a str, subject: &'a str, body: &'a str, lifetime_mins: i32) -> Self {
        Self {
            kind,
            recipient,
            subject,
            body,
            lifetime_mins,
            user_id: None,
            template: None,
            parameters: &[],
            locale: Locale::default(),
        }
    }
}

pub struct QueuedEmail {
    pub id: Uuid,
    pub kind: String,
    pub recipient: String,
    pub subject: String,
    pub body: String,
    pub user_id: Option<Uuid>,
    pub template: Option<String>,
    pub parameters: Vec<String>,
    pub locale: Locale,
    /// Includes the current one.
    pub attempts: i32,
}

pub struct ExpiredEmail {
    /// Meta accepted it as a WhatsApp message, and never said what became of it.
    pub on_whatsapp: bool,
    pub kind: String,
    pub recipient: String,
}

pub async fn queue(executor: impl PgExecutor<'_>, email: &NewEmail<'_>) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO outbox (id, kind, recipient, subject, body, expires_at, user_id, template, parameters, locale)
         VALUES ($1, $2, $3, $4, $5, now() + make_interval(mins => $6::int), $7, $8, $9, $10)",
        Uuid::new_v4(),
        email.kind,
        email.recipient,
        email.subject,
        email.body,
        email.lifetime_mins,
        email.user_id,
        email.template,
        email.parameters,
        email.locale as Locale,
    )
    .execute(executor)
    .await?;
    Ok(())
}

/// Takes the next due email, and hides it from other instances until its next attempt: in
/// 2 minutes, then 4, up to an hour. An instance that dies while sending therefore loses nothing.
pub async fn claim(pool: &PgPool) -> Result<Option<QueuedEmail>, sqlx::Error> {
    sqlx::query_as!(
        QueuedEmail,
        r#"UPDATE outbox
         SET attempts = attempts + 1, next_attempt_at = now() + make_interval(mins => least(60, 2 * (2 ^ least(attempts, 5))::int))
         WHERE id = (
             SELECT id FROM outbox
             WHERE next_attempt_at <= now() AND expires_at > now()
             ORDER BY next_attempt_at
             LIMIT 1
             FOR UPDATE SKIP LOCKED
         )
         RETURNING id, kind, recipient, subject, body, user_id, template, parameters, locale AS "locale: Locale", attempts"#,
    )
    .fetch_optional(pool)
    .await
}

pub async fn delete(pool: &PgPool, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM outbox WHERE id = $1", id).execute(pool).await?;
    Ok(())
}

/// Meta accepted the message. The email waits, in case Meta reports a failure later. Does
/// nothing if it already has.
pub async fn wait_for_report(pool: &PgPool, id: Uuid, message_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE outbox SET whatsapp_message_id = $2, next_attempt_at = 'infinity' WHERE id = $1 AND template IS NOT NULL",
        id,
        message_id
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Meta refused the message while we were sending. The email replaces it, and this instance keeps
/// it: another one must not send it too.
pub async fn refused(pool: &PgPool, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!("UPDATE outbox SET template = NULL WHERE id = $1", id).execute(pool).await?;
    Ok(())
}

/// Meta reported a failure, so the email goes out instead. A repeated report changes nothing.
/// The message is found by Meta's id, or by ours if Meta was faster than us.
pub async fn fall_back(pool: &PgPool, message_id: Option<&str>, id: Option<Uuid>) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "UPDATE outbox SET template = NULL, whatsapp_message_id = NULL, next_attempt_at = now(), expires_at = now() + interval '1 day'
         WHERE (whatsapp_message_id = NULLIF($1, '') OR id = $2) AND template IS NOT NULL",
        message_id,
        id,
    )
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

/// The message arrived, so the email is not needed.
pub async fn delivered(pool: &PgPool, message_id: &str, id: Option<Uuid>) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM outbox WHERE (whatsapp_message_id = NULLIF($1, '') OR id = $2) AND template IS NOT NULL", message_id, id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn take_expired(pool: &PgPool) -> Result<Vec<ExpiredEmail>, sqlx::Error> {
    sqlx::query_as!(
        ExpiredEmail,
        r#"DELETE FROM outbox WHERE expires_at <= now() RETURNING whatsapp_message_id IS NOT NULL AS "on_whatsapp!", kind, recipient"#
    )
    .fetch_all(pool)
    .await
}
