use crate::model::settings::Settings;
use sqlx::PgExecutor;

pub async fn get(executor: impl PgExecutor<'_>) -> Result<Settings, sqlx::Error> {
    sqlx::query_as!(
        Settings,
        "SELECT commission_bps, advance_bps, price_tolerance_bps, request_open_hours, max_open_requests, offer_valid_hours, order_deadline_hours,
                delivery_code_digits, delivery_code_attempts, delivery_attempts
         FROM settings"
    )
    .fetch_one(executor)
    .await
}

pub async fn set(executor: impl PgExecutor<'_>, settings: &Settings) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE settings
         SET commission_bps = $1, advance_bps = $2, price_tolerance_bps = $3, request_open_hours = $4, offer_valid_hours = $5,
             order_deadline_hours = $6, delivery_code_digits = $7, delivery_code_attempts = $8, delivery_attempts = $9, max_open_requests = $10",
        settings.commission_bps,
        settings.advance_bps,
        settings.price_tolerance_bps,
        settings.request_open_hours,
        settings.offer_valid_hours,
        settings.order_deadline_hours,
        settings.delivery_code_digits,
        settings.delivery_code_attempts,
        settings.delivery_attempts,
        settings.max_open_requests,
    )
    .execute(executor)
    .await?;
    Ok(())
}
