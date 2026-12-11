//! Fixed-window counters shared by every instance. The database clock decides the window.

use sqlx::PgPool;

/// Counts one attempt and returns the window's total, including it.
pub async fn hit(pool: &PgPool, bucket: &str, key_hash: &[u8], window_secs: i32) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar!(
        r#"INSERT INTO rate_limits (bucket, key_hash, window_start, hits)
           VALUES ($1, $2, date_bin(make_interval(secs => $3::int), now(), timestamptz 'epoch'), 1)
           ON CONFLICT (bucket, key_hash, window_start) DO UPDATE SET hits = rate_limits.hits + 1
           RETURNING hits"#,
        bucket,
        key_hash,
        window_secs,
    )
    .fetch_one(pool)
    .await
}

pub async fn current(pool: &PgPool, bucket: &str, key_hash: &[u8], window_secs: i32) -> Result<i32, sqlx::Error> {
    let hits = sqlx::query_scalar!(
        r#"SELECT hits FROM rate_limits
           WHERE bucket = $1 AND key_hash = $2
             AND window_start = date_bin(make_interval(secs => $3::int), now(), timestamptz 'epoch')"#,
        bucket,
        key_hash,
        window_secs,
    )
    .fetch_optional(pool)
    .await?;
    Ok(hits.unwrap_or(0))
}

/// Deletes windows that have ended, whatever the limit: none lasts over an hour.
pub async fn prune(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM rate_limits WHERE window_start < now() - interval '2 hours'").execute(pool).await?;
    Ok(())
}
