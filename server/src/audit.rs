//! Changes and their audit entries, which succeed or fail together.

use crate::error::ApiError;
use crate::fail;
use crate::services::Services;
use common::dal::audit::{self, NewAuditEntry};
use sqlx::{Postgres, Transaction};

pub async fn begin(services: &Services) -> Result<Transaction<'static, Postgres>, ApiError> {
    services.pool.begin().await.map_err(|error| fail!("audit.begin", error))
}

/// Commits the change with its entry.
pub async fn commit(mut transaction: Transaction<'static, Postgres>, entry: &NewAuditEntry<'_>) -> Result<(), ApiError> {
    audit::record(&mut *transaction, entry).await.map_err(|error| fail!("audit.record", error))?;
    transaction.commit().await.map_err(|error| fail!("audit.commit", error))
}
