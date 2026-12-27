use crate::model::store::Store;
use sqlx::PgExecutor;
use uuid::Uuid;

pub async fn all(executor: impl PgExecutor<'_>) -> Result<Vec<Store>, sqlx::Error> {
    sqlx::query_as!(Store, "SELECT id, name, country, domain, active FROM stores ORDER BY lower(name), id")
        .fetch_all(executor)
        .await
}

pub async fn find_active(executor: impl PgExecutor<'_>, id: Uuid) -> Result<Option<Store>, sqlx::Error> {
    sqlx::query_as!(Store, "SELECT id, name, country, domain, active FROM stores WHERE id = $1 AND active", id)
        .fetch_optional(executor)
        .await
}

/// Creates or changes a store. Returns `false` if its country is not one where goods are bought,
/// or if that country has another store of this name.
pub async fn save(executor: impl PgExecutor<'_>, store: &Store) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "INSERT INTO stores (id, name, country, domain, active)
         SELECT $1, $2, code, $4, $5 FROM countries
         WHERE code = $3 AND origin AND NOT EXISTS (SELECT 1 FROM stores WHERE country = $3 AND lower(name) = lower($2) AND id <> $1)
         ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, country = EXCLUDED.country, domain = EXCLUDED.domain, active = EXCLUDED.active",
        store.id,
        store.name.trim(),
        store.country,
        store.domain,
        store.active,
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}
