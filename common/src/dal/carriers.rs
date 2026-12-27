use crate::model::carrier::{CarrierOption, CarrierStatus, DeliveryZone};
use crate::model::enums::DeliveryMode;
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

pub async fn zones(pool: &PgPool, organisation_id: Uuid) -> Result<Vec<DeliveryZone>, sqlx::Error> {
    sqlx::query_as!(
        DeliveryZone,
        r#"SELECT z.city_id, z.mode AS "mode: DeliveryMode", z.lead_days_min, z.lead_days_max
           FROM delivery_zones z JOIN cities c ON c.id = z.city_id
           WHERE z.organisation_id = $1 ORDER BY c.country, lower(c.name), z.mode"#,
        organisation_id
    )
    .fetch_all(pool)
    .await
}

/// Adds a zone, or changes its lead time. Returns the city's name, or `None` if it does not exist.
pub async fn save_zone(executor: impl PgExecutor<'_>, organisation_id: Uuid, zone: &DeliveryZone) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"INSERT INTO delivery_zones (organisation_id, city_id, mode, lead_days_min, lead_days_max) SELECT $1, id, $3, $4, $5 FROM cities WHERE id = $2
           ON CONFLICT (organisation_id, city_id, mode) DO UPDATE SET lead_days_min = EXCLUDED.lead_days_min, lead_days_max = EXCLUDED.lead_days_max
           RETURNING (SELECT name FROM cities WHERE id = city_id) AS "name!""#,
        organisation_id,
        zone.city_id,
        zone.mode as DeliveryMode,
        zone.lead_days_min,
        zone.lead_days_max,
    )
    .fetch_optional(executor)
    .await
}

/// Returns the city's name, or `None` if there was no such zone.
pub async fn remove_zone(executor: impl PgExecutor<'_>, organisation_id: Uuid, city_id: Uuid, mode: DeliveryMode) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "DELETE FROM delivery_zones z USING cities c WHERE c.id = z.city_id AND z.organisation_id = $1 AND z.city_id = $2 AND z.mode = $3 RETURNING c.name",
        organisation_id,
        city_id,
        mode as DeliveryMode,
    )
    .fetch_optional(executor)
    .await
}

pub async fn set_status(executor: impl PgExecutor<'_>, organisation_id: Uuid, status: CarrierStatus) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "UPDATE organisations SET activated_at = CASE WHEN $2 THEN COALESCE(activated_at, now()) END, preferred = $3 WHERE id = $1",
        organisation_id,
        status.active,
        status.preferred,
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// The carriers a customer can choose for a city and delivery mode, preferred ones first.
/// Collecting a parcel takes an open pickup point in that city.
pub async fn serving(pool: &PgPool, city_id: Uuid, mode: DeliveryMode) -> Result<Vec<CarrierOption>, sqlx::Error> {
    sqlx::query_as!(
        CarrierOption,
        r#"SELECT o.id AS organisation_id, o.name, o.preferred, z.lead_days_min, z.lead_days_max
           FROM delivery_zones z JOIN organisations o ON o.id = z.organisation_id
           WHERE z.city_id = $1 AND z.mode = $2 AND o.activated_at IS NOT NULL
             AND ($2 = 'home'::delivery_mode OR EXISTS (
                 SELECT 1 FROM carrier_sites c JOIN sites s ON s.id = c.site_id
                 WHERE c.organisation_id = o.id AND s.city_id = z.city_id AND s.status = 'active'
             ))
           ORDER BY o.preferred DESC, o.name, o.id"#,
        city_id,
        mode as DeliveryMode,
    )
    .fetch_all(pool)
    .await
}
