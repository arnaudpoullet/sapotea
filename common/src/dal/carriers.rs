use crate::model::carrier::{CarrierOption, CarrierStatus, DeliveryZone};
use crate::model::enums::DeliveryMode;
use crate::model::places::City;
use crate::model::request::{DestinationOption, PickupPoint};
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
        "UPDATE organisations SET activated_at = CASE WHEN $2 THEN COALESCE(activated_at, now()) END, preferred = $3 WHERE id = $1 AND kind = 'carrier'",
        organisation_id,
        status.active,
        status.preferred,
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// The carriers a customer can choose for a city and delivery mode, preferred ones first.
/// To collect a parcel, they must use the chosen pickup point.
pub async fn serving(executor: impl PgExecutor<'_>, city_id: Uuid, mode: DeliveryMode, pickup_point_id: Option<Uuid>) -> Result<Vec<CarrierOption>, sqlx::Error> {
    sqlx::query_as!(
        CarrierOption,
        r#"SELECT o.id AS organisation_id, o.name, o.preferred, z.lead_days_min, z.lead_days_max
           FROM delivery_zones z JOIN organisations o ON o.id = z.organisation_id
           WHERE z.city_id = $1 AND z.mode = $2 AND o.activated_at IS NOT NULL
             AND ($2 = 'home'::delivery_mode OR EXISTS (
                 SELECT 1 FROM carrier_sites c JOIN sites s ON s.id = c.site_id
                 WHERE c.organisation_id = o.id AND s.id = $3 AND s.city_id = z.city_id AND s.status = 'active'
             ))
           ORDER BY o.preferred DESC, o.name, o.id"#,
        city_id,
        mode as DeliveryMode,
        pickup_point_id,
    )
    .fetch_all(executor)
    .await
}

/// Where at least one active carrier delivers goods bought in the country `origin`, at a price that
/// is valid now.
pub async fn destinations(executor: impl PgExecutor<'_>, origin: &str) -> Result<Vec<DestinationOption>, sqlx::Error> {
    // One row for each city and pickup point, or for the city alone if it has none.
    let rows = sqlx::query!(
        r#"WITH zones AS (
               SELECT z.organisation_id, z.city_id, z.mode
               FROM delivery_zones z JOIN organisations o ON o.id = z.organisation_id JOIN cities c ON c.id = z.city_id
               WHERE o.activated_at IS NOT NULL AND EXISTS (
                   SELECT 1 FROM rate_cards r
                   WHERE r.organisation_id = o.id AND r.origin = $1 AND r.destination = c.country
                     AND r.valid_from <= now() AND (r.valid_until IS NULL OR r.valid_until > now())
               )
           ), points AS (
               SELECT DISTINCT s.id, s.city_id, s.name, s.address, s.landmarks
               FROM sites s JOIN carrier_sites c ON c.site_id = s.id
               JOIN zones z ON z.organisation_id = c.organisation_id AND z.city_id = s.city_id AND z.mode = 'pickup_point'
               WHERE s.kind = 'pickup_point' AND s.status = 'active'
           )
           SELECT c.id AS city_id, c.country, c.name AS city, EXISTS (SELECT 1 FROM zones z WHERE z.city_id = c.id AND z.mode = 'home') AS "home!",
                  p.id AS "point_id?", p.name AS "point?", p.address AS "address?", p.landmarks AS "landmarks?"
           FROM cities c LEFT JOIN points p ON p.city_id = c.id
           WHERE p.id IS NOT NULL OR EXISTS (SELECT 1 FROM zones z WHERE z.city_id = c.id AND z.mode = 'home')
           ORDER BY c.country, lower(c.name), c.id, lower(p.name), p.id"#,
        origin
    )
    .fetch_all(executor)
    .await?;
    let mut options: Vec<DestinationOption> = Vec::new();
    for row in rows {
        if options.last().is_none_or(|option| option.city.id != row.city_id) {
            options.push(DestinationOption {
                city: City {
                    id: row.city_id,
                    country: row.country,
                    name: row.city,
                },
                home: row.home,
                pickup_points: Vec::new(),
            });
        }
        let point = row.point_id.zip(row.point).zip(row.address.zip(row.landmarks));
        if let (Some(option), Some(((id, name), (address, landmarks)))) = (options.last_mut(), point) {
            option.pickup_points.push(PickupPoint { id, name, address, landmarks });
        }
    }
    Ok(options)
}
