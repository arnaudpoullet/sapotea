use crate::model::enums::{OrganisationRole, ShopperStatus};
use crate::model::phone::Phone;
use crate::model::shopper::{Shopper, ShopperApplication, ShopperMember};
use sqlx::{PgConnection, PgExecutor};
use std::collections::HashMap;
use uuid::Uuid;

/// The public name of a shopper whose first name is unknown.
const UNNAMED: &str = "Shopper";

pub async fn status(executor: impl PgExecutor<'_>, organisation_id: Uuid) -> Result<Option<ShopperStatus>, sqlx::Error> {
    sqlx::query_scalar!(r#"SELECT status AS "status: ShopperStatus" FROM shoppers WHERE organisation_id = $1"#, organisation_id)
        .fetch_optional(executor)
        .await
}

/// Whether goods are bought in this country.
pub async fn is_origin(executor: impl PgExecutor<'_>, country: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(r#"SELECT EXISTS (SELECT 1 FROM countries WHERE code = $1 AND origin) AS "exists!""#, country)
        .fetch_one(executor)
        .await
}

/// Applies, or corrects an application. The first time, this creates the organisation, named after
/// its owner. Returns `false` once an admin has approved or suspended it.
pub async fn apply(connection: &mut PgConnection, user_id: Uuid, application: &ShopperApplication) -> Result<bool, sqlx::Error> {
    let presentation = application.presentation.trim();
    // Locked, so that applying twice at once makes one organisation.
    // A social login without a first name leaves the start of the address, which customers must not see.
    let first_name = sqlx::query_scalar!(
        "SELECT CASE WHEN first_name <> split_part(email, '@', 1) THEN first_name END FROM users WHERE id = $1 FOR NO KEY UPDATE",
        user_id
    )
    .fetch_one(&mut *connection)
    .await?;
    let own = sqlx::query_scalar!(
        "SELECT s.organisation_id FROM shoppers s JOIN memberships m ON m.organisation_id = s.organisation_id
         WHERE m.user_id = $1 AND 'owner' = ANY (m.roles)",
        user_id
    )
    .fetch_optional(&mut *connection)
    .await?;
    if let Some(organisation_id) = own {
        let result = sqlx::query!(
            "UPDATE shoppers SET status = 'pending', country = $2, presentation = $3, status_since = now()
             WHERE organisation_id = $1 AND status IN ('pending', 'rejected')",
            organisation_id,
            application.country,
            presentation,
        )
        .execute(connection)
        .await?;
        return Ok(result.rows_affected() == 1);
    }
    let organisation_id = create_organisation(connection, first_name.as_deref()).await?;
    sqlx::query!(
        "INSERT INTO memberships (organisation_id, user_id, roles, all_sites) VALUES ($1, $2, $3, true)",
        organisation_id,
        user_id,
        &[OrganisationRole::Owner] as &[OrganisationRole],
    )
    .execute(&mut *connection)
    .await?;
    sqlx::query!(
        "INSERT INTO shoppers (organisation_id, status, country, presentation) VALUES ($1, 'pending', $2, $3)",
        organisation_id,
        application.country,
        presentation,
    )
    .execute(connection)
    .await?;
    Ok(true)
}

/// Public names are unique: `Ada`, then `Ada 2`. Without a first name, `Shopper 1`, then `Shopper 2`.
async fn create_organisation(connection: &mut PgConnection, first_name: Option<&str>) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    let base = first_name.unwrap_or(UNNAMED);
    let taken = sqlx::query_scalar!(
        r#"SELECT count(*) AS "taken!" FROM organisations
           WHERE kind = 'shopper' AND (lower(name) = lower($1) OR starts_with(lower(name), lower($1) || ' '))"#,
        base
    )
    .fetch_one(&mut *connection)
    .await?;
    let mut number = taken + 1;
    loop {
        let name = if number == 1 && first_name.is_some() { base.to_owned() } else { format!("{base} {number}") };
        // Someone else may take the name first.
        let result = sqlx::query!(
            "INSERT INTO organisations (id, name, kind) VALUES ($1, $2, 'shopper') ON CONFLICT (lower(name)) WHERE kind = 'shopper' DO NOTHING",
            id,
            name
        )
        .execute(&mut *connection)
        .await?;
        if result.rows_affected() == 1 {
            return Ok(id);
        }
        number += 1;
    }
}

/// Returns `false` if the shopper is no longer at the status `from`, or has changed the application.
pub async fn set_status(executor: impl PgExecutor<'_>, organisation_id: Uuid, from: ShopperStatus, to: ShopperStatus, read: &ShopperApplication) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "UPDATE shoppers SET status = $3, status_since = now() WHERE organisation_id = $1 AND status = $2 AND country = $4 AND presentation = $5",
        organisation_id,
        from as ShopperStatus,
        to as ShopperStatus,
        read.country,
        read.presentation,
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Keeps offers from being made or accepted until the transaction ends. Call it before a change that
/// may leave the shopper without an active member. Returns `false` for a carrier.
pub async fn lock(executor: impl PgExecutor<'_>, organisation_id: Uuid) -> Result<bool, sqlx::Error> {
    let locked = sqlx::query_scalar!("SELECT organisation_id FROM shoppers WHERE organisation_id = $1 FOR UPDATE", organisation_id)
        .fetch_optional(executor)
        .await?;
    Ok(locked.is_some())
}

/// Like `lock`, for every shopper organisation that this person belongs to. Returns them.
pub async fn lock_of_member(executor: impl PgExecutor<'_>, user_id: Uuid) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT s.organisation_id FROM shoppers s JOIN memberships m ON m.organisation_id = s.organisation_id
         WHERE m.user_id = $1 ORDER BY s.organisation_id FOR UPDATE OF s",
        user_id
    )
    .fetch_all(executor)
    .await
}

/// Members whose account is not suspended, the owner first.
pub async fn active_members(executor: impl PgExecutor<'_>, organisation_id: Uuid) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT u.id FROM memberships m JOIN users u ON u.id = m.user_id
         WHERE m.organisation_id = $1 AND u.suspended_at IS NULL ORDER BY 'owner' = ANY (m.roles) DESC, u.id",
        organisation_id
    )
    .fetch_all(executor)
    .await
}

/// `None` if the owner's account is suspended.
pub async fn active_owner(executor: impl PgExecutor<'_>, organisation_id: Uuid) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT u.id FROM memberships m JOIN users u ON u.id = m.user_id
         WHERE m.organisation_id = $1 AND 'owner' = ANY (m.roles) AND u.suspended_at IS NULL",
        organisation_id
    )
    .fetch_optional(executor)
    .await
}

/// Those who wait for a decision come first.
pub async fn all(connection: &mut PgConnection) -> Result<Vec<Shopper>, sqlx::Error> {
    let people = sqlx::query!(
        r#"SELECT m.organisation_id, u.id, u.first_name || ' ' || u.last_name AS "name!", u.email, u.phone AS "phone: Phone",
                  'owner' = ANY (m.roles) AS "owner!", u.suspended_at IS NOT NULL AS "suspended!"
           FROM shoppers s JOIN memberships m ON m.organisation_id = s.organisation_id JOIN users u ON u.id = m.user_id
           ORDER BY 'owner' = ANY (m.roles) DESC, u.last_name, u.first_name, u.id"#
    )
    .fetch_all(&mut *connection)
    .await?;
    let mut members: HashMap<Uuid, Vec<ShopperMember>> = HashMap::new();
    for row in people {
        members.entry(row.organisation_id).or_default().push(ShopperMember {
            user_id: row.id,
            name: row.name,
            email: row.email,
            phone: row.phone,
            owner: row.owner,
            suspended: row.suspended,
        });
    }
    let rows = sqlx::query!(
        r#"SELECT o.id, o.name, s.status AS "status: ShopperStatus", s.country, s.presentation
           FROM shoppers s JOIN organisations o ON o.id = s.organisation_id
           ORDER BY s.status, s.status_since, o.id"#
    )
    .fetch_all(connection)
    .await?;
    let shoppers = rows.into_iter().map(|row| Shopper {
        organisation_id: row.id,
        name: row.name,
        status: row.status,
        application: ShopperApplication {
            country: row.country,
            presentation: row.presentation,
        },
        members: members.remove(&row.id).unwrap_or_default(),
    });
    Ok(shoppers.collect())
}
