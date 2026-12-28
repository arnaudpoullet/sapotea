use crate::model::enums::{DeliveryMode, Locale, RateMethod, SurchargeKind, TransportMode};
use crate::model::pricing::{Catalogue, GoodsType, PackageSize, RateCard, RateCardDetails, RateRule, Surcharge};
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

/// Whether a rate card was saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saved {
    Yes,
    /// Someone changed it since the admin loaded it.
    Outdated,
    /// There is no such card.
    NotFound,
}

pub async fn catalogue(connection: &mut PgConnection) -> Result<Catalogue, sqlx::Error> {
    let goods_types = sqlx::query_as!(
        GoodsType,
        "SELECT g.id, fr.name AS name_fr, en.name AS name_en, g.active
         FROM goods_types g
         JOIN goods_type_names fr ON fr.goods_type_id = g.id AND fr.locale = 'fr'
         JOIN goods_type_names en ON en.goods_type_id = g.id AND en.locale = 'en'
         ORDER BY lower(en.name), g.id"
    )
    .fetch_all(&mut *connection)
    .await?;
    let package_sizes = sqlx::query_as!(
        PackageSize,
        "SELECT p.id, fr.name AS name_fr, en.name AS name_en, p.length_mm, p.width_mm, p.height_mm, p.max_weight_g, p.active
         FROM package_sizes p
         JOIN package_size_names fr ON fr.package_size_id = p.id AND fr.locale = 'fr'
         JOIN package_size_names en ON en.package_size_id = p.id AND en.locale = 'en'
         ORDER BY p.length_mm::bigint * p.width_mm * p.height_mm, p.id"
    )
    .fetch_all(connection)
    .await?;
    Ok(Catalogue { goods_types, package_sizes })
}

pub async fn save_goods_type(connection: &mut PgConnection, goods_type: &GoodsType) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO goods_types (id, active) VALUES ($1, $2) ON CONFLICT (id) DO UPDATE SET active = EXCLUDED.active",
        goods_type.id,
        goods_type.active,
    )
    .execute(&mut *connection)
    .await?;
    for (locale, name) in [(Locale::Fr, &goods_type.name_fr), (Locale::En, &goods_type.name_en)] {
        sqlx::query!(
            "INSERT INTO goods_type_names (goods_type_id, locale, name) VALUES ($1, $2, $3)
             ON CONFLICT (goods_type_id, locale) DO UPDATE SET name = EXCLUDED.name",
            goods_type.id,
            locale as Locale,
            name.trim(),
        )
        .execute(&mut *connection)
        .await?;
    }
    Ok(())
}

/// Whether this changes dimensions that priced an offer or a parcel. Locks the size, so that no new offer starts using it.
pub async fn changes_used_size(connection: &mut PgConnection, size: &PackageSize) -> Result<bool, sqlx::Error> {
    let stored = sqlx::query!("SELECT length_mm, width_mm, height_mm FROM package_sizes WHERE id = $1 FOR UPDATE", size.id)
        .fetch_optional(&mut *connection)
        .await?;
    if stored.is_none_or(|stored| (stored.length_mm, stored.width_mm, stored.height_mm) == (size.length_mm, size.width_mm, size.height_mm)) {
        return Ok(false);
    }
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM offers WHERE package_size_id = $1) OR EXISTS (SELECT 1 FROM items WHERE package_size_id = $1) AS "used!""#,
        size.id
    )
    .fetch_one(connection)
    .await
}

pub async fn save_package_size(connection: &mut PgConnection, size: &PackageSize) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO package_sizes (id, length_mm, width_mm, height_mm, max_weight_g, active) VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (id) DO UPDATE SET length_mm = EXCLUDED.length_mm, width_mm = EXCLUDED.width_mm, height_mm = EXCLUDED.height_mm,
                                        max_weight_g = EXCLUDED.max_weight_g, active = EXCLUDED.active",
        size.id,
        size.length_mm,
        size.width_mm,
        size.height_mm,
        size.max_weight_g,
        size.active,
    )
    .execute(&mut *connection)
    .await?;
    for (locale, name) in [(Locale::Fr, &size.name_fr), (Locale::En, &size.name_en)] {
        sqlx::query!(
            "INSERT INTO package_size_names (package_size_id, locale, name) VALUES ($1, $2, $3)
             ON CONFLICT (package_size_id, locale) DO UPDATE SET name = EXCLUDED.name",
            size.id,
            locale as Locale,
            name.trim(),
        )
        .execute(&mut *connection)
        .await?;
    }
    Ok(())
}

/// Newest first within a route.
pub async fn cards(connection: &mut PgConnection, organisation_id: Uuid) -> Result<Vec<RateCard>, sqlx::Error> {
    let ids = sqlx::query_scalar!(
        "SELECT id FROM rate_cards WHERE organisation_id = $1 ORDER BY origin, destination, mode, valid_from DESC, created_at DESC, id",
        organisation_id
    )
    .fetch_all(&mut *connection)
    .await?;
    let mut cards = Vec::with_capacity(ids.len());
    for id in ids {
        cards.extend(card(connection, id).await?);
    }
    Ok(cards)
}

async fn card(connection: &mut PgConnection, id: Uuid) -> Result<Option<RateCard>, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT organisation_id, version, origin, destination, mode AS "mode: TransportMode", currency,
                  extract(epoch FROM valid_from)::bigint AS "valid_from!", extract(epoch FROM valid_until)::bigint AS valid_until,
                  lead_days_min, lead_days_max
           FROM rate_cards WHERE id = $1"#,
        id
    )
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let rules = sqlx::query_as!(
        RateRule,
        r#"SELECT goods_type_id, max_weight_g, max_side_mm, method AS "method: RateMethod", price, divisor, minimum, round_up_to_g
           FROM rate_rules WHERE rate_card_id = $1 ORDER BY position"#,
        id
    )
    .fetch_all(&mut *connection)
    .await?;
    let surcharges = sqlx::query_as!(
        Surcharge,
        r#"SELECT name, kind AS "kind: SurchargeKind", amount, delivery_mode AS "delivery_mode: DeliveryMode", city_id
           FROM surcharges WHERE rate_card_id = $1 ORDER BY position"#,
        id
    )
    .fetch_all(connection)
    .await?;
    Ok(Some(RateCard {
        id,
        organisation_id: row.organisation_id,
        version: row.version,
        details: RateCardDetails {
            origin: row.origin,
            destination: row.destination,
            mode: row.mode,
            currency: row.currency,
            valid_from: row.valid_from,
            valid_until: row.valid_until,
            lead_days_min: row.lead_days_min,
            lead_days_max: row.lead_days_max,
            rules,
            surcharges,
        },
    }))
}

/// Of the cards valid now, the one that started last. It cannot change until the transaction ends,
/// so that its rules and version belong together.
pub async fn current_card(connection: &mut PgConnection, organisation_id: Uuid, origin: &str, destination: &str, mode: TransportMode) -> Result<Option<RateCard>, sqlx::Error> {
    let id = sqlx::query_scalar!(
        "SELECT id FROM rate_cards
         WHERE organisation_id = $1 AND origin = $2 AND destination = $3 AND mode = $4
           AND valid_from <= now() AND (valid_until IS NULL OR valid_until > now())
         ORDER BY valid_from DESC, created_at DESC, id LIMIT 1 FOR SHARE",
        organisation_id,
        origin,
        destination,
        mode as TransportMode,
    )
    .fetch_optional(&mut *connection)
    .await?;
    match id {
        Some(id) => card(connection, id).await,
        None => Ok(None),
    }
}

/// Whether everything a card refers to exists: the route is open, and the carrier is known.
pub async fn is_known(executor: impl PgExecutor<'_>, organisation_id: Uuid, details: &RateCardDetails) -> Result<bool, sqlx::Error> {
    let goods_types: Vec<Uuid> = details.rules.iter().filter_map(|rule| rule.goods_type_id).collect();
    let cities: Vec<Uuid> = details.surcharges.iter().filter_map(|surcharge| surcharge.city_id).collect();
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM organisations WHERE id = $1 AND kind = 'carrier')
              AND EXISTS (SELECT 1 FROM countries WHERE code = $2 AND origin)
              AND EXISTS (SELECT 1 FROM countries WHERE code = $3 AND destination)
              AND NOT EXISTS (SELECT 1 FROM unnest($4::uuid[]) AS used (id) WHERE id NOT IN (SELECT id FROM goods_types))
              AND NOT EXISTS (SELECT 1 FROM unnest($5::uuid[]) AS used (id) WHERE id NOT IN (SELECT id FROM cities WHERE country = $3))
           AS "known!""#,
        organisation_id,
        details.origin,
        details.destination,
        &goods_types,
        &cities,
    )
    .fetch_one(executor)
    .await
}

pub async fn create_card(connection: &mut PgConnection, id: Uuid, organisation_id: Uuid, details: &RateCardDetails) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO rate_cards (id, organisation_id, origin, destination, mode, currency, valid_from, valid_until, lead_days_min, lead_days_max)
         VALUES ($1, $2, $3, $4, $5, $6, to_timestamp($7::bigint), to_timestamp($8::bigint), $9, $10)",
        id,
        organisation_id,
        details.origin,
        details.destination,
        details.mode as TransportMode,
        details.currency,
        details.valid_from,
        details.valid_until,
        details.lead_days_min,
        details.lead_days_max,
    )
    .execute(&mut *connection)
    .await?;
    add_lines(connection, id, details).await
}

/// Replaces a card and its lines, if it is still at the version that the admin saw.
pub async fn update_card(connection: &mut PgConnection, id: Uuid, organisation_id: Uuid, seen: i32, details: &RateCardDetails) -> Result<Saved, sqlx::Error> {
    let version = sqlx::query_scalar!("SELECT version FROM rate_cards WHERE id = $1 AND organisation_id = $2 FOR UPDATE", id, organisation_id)
        .fetch_optional(&mut *connection)
        .await?;
    match version {
        None => return Ok(Saved::NotFound),
        Some(version) if version != seen => return Ok(Saved::Outdated),
        Some(_) => {}
    }
    sqlx::query!(
        "UPDATE rate_cards
         SET version = version + 1, origin = $2, destination = $3, mode = $4, currency = $5, valid_from = to_timestamp($6::bigint),
             valid_until = to_timestamp($7::bigint), lead_days_min = $8, lead_days_max = $9
         WHERE id = $1",
        id,
        details.origin,
        details.destination,
        details.mode as TransportMode,
        details.currency,
        details.valid_from,
        details.valid_until,
        details.lead_days_min,
        details.lead_days_max,
    )
    .execute(&mut *connection)
    .await?;
    sqlx::query!("DELETE FROM rate_rules WHERE rate_card_id = $1", id).execute(&mut *connection).await?;
    sqlx::query!("DELETE FROM surcharges WHERE rate_card_id = $1", id).execute(&mut *connection).await?;
    add_lines(connection, id, details).await?;
    Ok(Saved::Yes)
}

async fn add_lines(connection: &mut PgConnection, id: Uuid, details: &RateCardDetails) -> Result<(), sqlx::Error> {
    for (position, rule) in (0..).zip(&details.rules) {
        sqlx::query!(
            "INSERT INTO rate_rules (rate_card_id, position, goods_type_id, max_weight_g, max_side_mm, method, price, divisor, minimum, round_up_to_g)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
            id,
            position,
            rule.goods_type_id,
            rule.max_weight_g,
            rule.max_side_mm,
            rule.method as RateMethod,
            rule.price,
            rule.divisor,
            rule.minimum,
            rule.round_up_to_g,
        )
        .execute(&mut *connection)
        .await?;
    }
    for (position, surcharge) in (0..).zip(&details.surcharges) {
        sqlx::query!(
            "INSERT INTO surcharges (rate_card_id, position, name, kind, amount, delivery_mode, city_id) VALUES ($1, $2, $3, $4, $5, $6, $7)",
            id,
            position,
            surcharge.name.trim(),
            surcharge.kind as SurchargeKind,
            surcharge.amount,
            surcharge.delivery_mode as Option<DeliveryMode>,
            surcharge.city_id,
        )
        .execute(&mut *connection)
        .await?;
    }
    Ok(())
}
