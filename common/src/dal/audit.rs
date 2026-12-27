//! Who did what. Written in the transaction of the change itself, so neither exists without the other.

use crate::model::audit::{AuditAction, AuditEntry};
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

pub struct NewAuditEntry<'a> {
    pub actor_id: Uuid,
    pub action: AuditAction,
    pub organisation_id: Option<Uuid>,
    pub site_id: Option<Uuid>,
    pub subject_id: Option<Uuid>,
    /// Must not hold an email address or a phone number.
    pub detail: &'a str,
}

impl NewAuditEntry<'_> {
    pub fn new(actor_id: Uuid, action: AuditAction) -> Self {
        Self {
            actor_id,
            action,
            organisation_id: None,
            site_id: None,
            subject_id: None,
            detail: "",
        }
    }
}

pub async fn record(executor: impl PgExecutor<'_>, entry: &NewAuditEntry<'_>) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO audit_log (id, actor_id, action, organisation_id, site_id, subject_id, detail) VALUES ($1, $2, $3, $4, $5, $6, $7)",
        Uuid::new_v4(),
        entry.actor_id,
        entry.action as AuditAction,
        entry.organisation_id,
        entry.site_id,
        entry.subject_id,
        entry.detail,
    )
    .execute(executor)
    .await?;
    Ok(())
}

/// Newest first. Pages start at 0.
pub async fn list(pool: &PgPool, organisation_id: Option<Uuid>, page: i64, page_size: i64) -> Result<Vec<AuditEntry>, sqlx::Error> {
    sqlx::query_as!(
        AuditEntry,
        r#"SELECT a.id, extract(epoch FROM a.created_at)::bigint AS "at!", u.first_name || ' ' || u.last_name AS actor,
                  a.action AS "action: AuditAction", o.name AS "organisation?", s.name AS "site?", t.first_name || ' ' || t.last_name AS subject, a.detail
           FROM audit_log a
           LEFT JOIN users u ON u.id = a.actor_id
           LEFT JOIN users t ON t.id = a.subject_id
           LEFT JOIN sites s ON s.id = a.site_id
           LEFT JOIN organisations o ON o.id = a.organisation_id
           WHERE $1::uuid IS NULL OR a.organisation_id = $1
           ORDER BY a.created_at DESC, a.id
           LIMIT $2 OFFSET $3"#,
        organisation_id,
        page_size,
        page * page_size,
    )
    .fetch_all(pool)
    .await
}
