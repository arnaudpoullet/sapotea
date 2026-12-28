use crate::model::enums::Locale;
use crate::model::places::{City, Country, Currency, NewCity, Places};
use sqlx::{PgConnection, PgExecutor, PgPool};
use uuid::Uuid;

pub async fn all(pool: &PgPool) -> Result<Places, sqlx::Error> {
    let currencies = sqlx::query_as!(Currency, "SELECT code, decimals, per_euro, min_difference FROM currencies ORDER BY code")
        .fetch_all(pool)
        .await?;
    let countries = sqlx::query_as!(
        Country,
        "SELECT c.code, c.currency, fr.name AS name_fr, en.name AS name_en, c.origin, c.destination
         FROM countries c
         JOIN country_names fr ON fr.country = c.code AND fr.locale = 'fr'
         JOIN country_names en ON en.country = c.code AND en.locale = 'en'
         ORDER BY c.code"
    )
    .fetch_all(pool)
    .await?;
    let cities = sqlx::query_as!(City, "SELECT id, country, name FROM cities ORDER BY country, lower(name)").fetch_all(pool).await?;
    Ok(Places { currencies, countries, cities })
}

/// Creates a currency, or changes its rate and its minimum difference. Returns `false` when asked to change its decimals,
/// which would change what every stored amount means.
pub async fn save_currency(executor: impl PgExecutor<'_>, currency: &Currency) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "INSERT INTO currencies (code, decimals, per_euro, min_difference) VALUES ($1, $2, $3, $4)
         ON CONFLICT (code) DO UPDATE SET per_euro = EXCLUDED.per_euro, min_difference = EXCLUDED.min_difference WHERE currencies.decimals = EXCLUDED.decimals",
        currency.code,
        currency.decimals,
        currency.per_euro,
        currency.min_difference,
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Creates or changes a country. Returns `false` if its currency does not exist.
pub async fn save_country(connection: &mut PgConnection, country: &Country) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "INSERT INTO countries (code, currency, origin, destination) SELECT $1, code, $3, $4 FROM currencies WHERE code = $2
         ON CONFLICT (code) DO UPDATE SET currency = EXCLUDED.currency, origin = EXCLUDED.origin, destination = EXCLUDED.destination",
        country.code,
        country.currency,
        country.origin,
        country.destination,
    )
    .execute(&mut *connection)
    .await?;
    if result.rows_affected() == 0 {
        return Ok(false);
    }
    for (locale, name) in [(Locale::Fr, &country.name_fr), (Locale::En, &country.name_en)] {
        sqlx::query!(
            "INSERT INTO country_names (country, locale, name) VALUES ($1, $2, $3)
             ON CONFLICT (country, locale) DO UPDATE SET name = EXCLUDED.name",
            country.code,
            locale as Locale,
            name.trim(),
        )
        .execute(&mut *connection)
        .await?;
    }
    Ok(true)
}

/// Returns `false` if the country does not exist, or already has a city of this name.
pub async fn add_city(executor: impl PgExecutor<'_>, id: Uuid, city: &NewCity) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "INSERT INTO cities (id, country, name) SELECT $1, code, $3 FROM countries WHERE code = $2 ON CONFLICT DO NOTHING",
        id,
        city.country,
        city.name.trim(),
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}

pub async fn city_exists(executor: impl PgExecutor<'_>, id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(r#"SELECT EXISTS (SELECT 1 FROM cities WHERE id = $1) AS "exists!""#, id).fetch_one(executor).await
}
