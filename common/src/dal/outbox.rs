//! Emails waiting to be sent. Instances share the work, and the database clock decides what is due.

use sqlx::PgPool;
use uuid::Uuid;

pub struct NewEmail<'a> {
    pub kind: &'a str,
    pub recipient: &'a str,
    pub subject: &'a str,
    pub body: &'a str,
    pub lifetime_mins: i32,
}

pub struct QueuedEmail {
    pub id: Uuid,
    pub kind: String,
    pub recipient: String,
    pub subject: String,
    pub body: String,
    /// Includes the current one.
    pub attempts: i32,
}

pub struct ExpiredEmail {
    pub kind: String,
    pub recipient: String,
}

pub async fn queue(pool: &PgPool, email: &NewEmail<'_>) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO outbox (id, kind, recipient, subject, body, expires_at) VALUES ($1, $2, $3, $4, $5, now() + make_interval(mins => $6::int))",
        Uuid::new_v4(),
        email.kind,
        email.recipient,
        email.subject,
        email.body,
        email.lifetime_mins,
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Takes the next due email, and hides it from other instances until its next attempt: in
/// 2 minutes, then 4, up to an hour. An instance that dies while sending therefore loses nothing.
pub async fn claim(pool: &PgPool) -> Result<Option<QueuedEmail>, sqlx::Error> {
    sqlx::query_as!(
        QueuedEmail,
        "UPDATE outbox
         SET attempts = attempts + 1, next_attempt_at = now() + make_interval(mins => least(60, 2 * (2 ^ least(attempts, 5))::int))
         WHERE id = (
             SELECT id FROM outbox
             WHERE next_attempt_at <= now() AND expires_at > now()
             ORDER BY next_attempt_at
             LIMIT 1
             FOR UPDATE SKIP LOCKED
         )
         RETURNING id, kind, recipient, subject, body, attempts",
    )
    .fetch_optional(pool)
    .await
}

pub async fn delete(pool: &PgPool, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM outbox WHERE id = $1", id).execute(pool).await?;
    Ok(())
}

pub async fn take_expired(pool: &PgPool) -> Result<Vec<ExpiredEmail>, sqlx::Error> {
    sqlx::query_as!(ExpiredEmail, "DELETE FROM outbox WHERE expires_at <= now() RETURNING kind, recipient")
        .fetch_all(pool)
        .await
}
