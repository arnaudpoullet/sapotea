use crate::model::access::{Access, SiteScope};
use crate::model::enums::{OrganisationKind, OrganisationRole, ShopperStatus};
use crate::model::organisation::{Member, Membership, OrganisationSummary, ReceivedInvitation, SentInvitation};
use sqlx::{PgConnection, PgExecutor, PgPool};
use uuid::Uuid;

/// Creates a carrier that waits for its owner to accept.
pub async fn create(connection: &mut PgConnection, id: Uuid, name: &str, owner_email: &str) -> Result<(), sqlx::Error> {
    sqlx::query!("INSERT INTO organisations (id, name, kind) VALUES ($1, $2, 'carrier')", id, name)
        .execute(&mut *connection)
        .await?;
    invite(connection, id, owner_email, &Access::owner()).await
}

/// Every carrier.
pub async fn list(pool: &PgPool) -> Result<Vec<OrganisationSummary>, sqlx::Error> {
    sqlx::query_as!(
        OrganisationSummary,
        r#"SELECT o.id, o.name,
                  (SELECT u.email FROM memberships m JOIN users u ON u.id = m.user_id
                   WHERE m.organisation_id = o.id AND 'owner' = ANY (m.roles)) AS owner_email,
                  (SELECT i.email FROM invitations i WHERE i.organisation_id = o.id AND 'owner' = ANY (i.roles)) AS invited_owner_email,
                  (SELECT count(*) FROM memberships m WHERE m.organisation_id = o.id) AS "member_count!",
                  o.activated_at IS NOT NULL AS "active!", o.preferred
           FROM organisations o WHERE o.kind = 'carrier' ORDER BY o.name, o.id"#
    )
    .fetch_all(pool)
    .await
}

/// Returns the organisation's name, if it exists.
pub async fn name(pool: &PgPool, id: Uuid) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!("SELECT name FROM organisations WHERE id = $1", id).fetch_optional(pool).await
}

/// Replaces the owner's pending invitation. Returns `false` if it was already accepted.
pub async fn replace_owner_invitation(executor: impl PgExecutor<'_>, organisation_id: Uuid, email: &str) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!("UPDATE invitations SET email = $2 WHERE organisation_id = $1 AND 'owner' = ANY (roles)", organisation_id, email)
        .execute(executor)
        .await?;
    Ok(result.rows_affected() == 1)
}

/// Inviting the same address again replaces what it was offered, except for the owner's invitation.
pub async fn invite(connection: &mut PgConnection, organisation_id: Uuid, email: &str, access: &Access) -> Result<(), sqlx::Error> {
    let invitation_id = sqlx::query_scalar!(
        "INSERT INTO invitations (id, organisation_id, email, roles, all_sites) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (organisation_id, lower(email)) DO UPDATE SET roles = EXCLUDED.roles, all_sites = EXCLUDED.all_sites
             WHERE NOT 'owner' = ANY (invitations.roles)
         RETURNING id",
        Uuid::new_v4(),
        organisation_id,
        email,
        &access.roles as &[OrganisationRole],
        access.sites == SiteScope::All,
    )
    .fetch_optional(&mut *connection)
    .await?;
    let Some(invitation_id) = invitation_id else {
        return Ok(());
    };
    sqlx::query!("DELETE FROM invitation_sites WHERE invitation_id = $1", invitation_id).execute(&mut *connection).await?;
    sqlx::query!("INSERT INTO invitation_sites (invitation_id, site_id) SELECT $1, unnest($2::uuid[])", invitation_id, listed(access))
        .execute(connection)
        .await?;
    Ok(())
}

/// The sites to store beside `all_sites`.
fn listed(access: &Access) -> &[Uuid] {
    match &access.sites {
        SiteScope::All => &[],
        SiteScope::Only(sites) => sites,
    }
}

fn stored(roles: Vec<OrganisationRole>, all_sites: bool, sites: Vec<Uuid>) -> Access {
    let sites = if all_sites { SiteScope::All } else { SiteScope::Only(sites) };
    Access { roles, sites }
}

/// Joins the organisation, and returns it. The address must be the one invited.
pub async fn accept_invitation(connection: &mut PgConnection, invitation_id: Uuid, user_id: Uuid, email: &str) -> Result<Option<Uuid>, sqlx::Error> {
    let organisation_id = sqlx::query_scalar!(
        "INSERT INTO memberships (organisation_id, user_id, roles, all_sites)
         SELECT organisation_id, $2, roles, all_sites FROM invitations WHERE id = $1 AND lower(email) = lower($3) FOR UPDATE
         RETURNING organisation_id",
        invitation_id,
        user_id,
        email,
    )
    .fetch_optional(&mut *connection)
    .await?;
    let Some(organisation_id) = organisation_id else {
        return Ok(None);
    };
    sqlx::query!(
        "INSERT INTO membership_sites (organisation_id, user_id, site_id) SELECT $1, $2, site_id FROM invitation_sites WHERE invitation_id = $3 FOR SHARE",
        organisation_id,
        user_id,
        invitation_id,
    )
    .execute(&mut *connection)
    .await?;
    sqlx::query!("DELETE FROM invitations WHERE id = $1", invitation_id).execute(connection).await?;
    Ok(Some(organisation_id))
}

/// Members' invitations only: the owner's belongs to the admin.
pub async fn cancel_invitation(executor: impl PgExecutor<'_>, organisation_id: Uuid, invitation_id: Uuid) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "DELETE FROM invitations WHERE id = $1 AND organisation_id = $2 AND NOT 'owner' = ANY (roles)",
        invitation_id,
        organisation_id
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// The owner cannot be removed.
pub async fn remove_member(executor: impl PgExecutor<'_>, organisation_id: Uuid, user_id: Uuid) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "DELETE FROM memberships WHERE organisation_id = $1 AND user_id = $2 AND NOT 'owner' = ANY (roles)",
        organisation_id,
        user_id
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// The owner keeps their role.
pub async fn set_access(connection: &mut PgConnection, organisation_id: Uuid, user_id: Uuid, access: &Access) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "UPDATE memberships SET roles = $3, all_sites = $4 WHERE organisation_id = $1 AND user_id = $2 AND NOT 'owner' = ANY (roles)",
        organisation_id,
        user_id,
        &access.roles as &[OrganisationRole],
        access.sites == SiteScope::All,
    )
    .execute(&mut *connection)
    .await?;
    if result.rows_affected() == 0 {
        return Ok(false);
    }
    sqlx::query!("DELETE FROM membership_sites WHERE organisation_id = $1 AND user_id = $2", organisation_id, user_id)
        .execute(&mut *connection)
        .await?;
    sqlx::query!(
        "INSERT INTO membership_sites (organisation_id, user_id, site_id) SELECT $1, $2, unnest($3::uuid[])",
        organisation_id,
        user_id,
        listed(access),
    )
    .execute(connection)
    .await?;
    Ok(true)
}

/// `None` for someone who is not a member.
pub async fn membership(pool: &PgPool, user_id: Uuid, organisation_id: Uuid) -> Result<Option<Membership>, sqlx::Error> {
    Ok(find_memberships(pool, user_id, Some(organisation_id)).await?.pop())
}

pub async fn memberships(pool: &PgPool, user_id: Uuid) -> Result<Vec<Membership>, sqlx::Error> {
    find_memberships(pool, user_id, None).await
}

async fn find_memberships(pool: &PgPool, user_id: Uuid, organisation_id: Option<Uuid>) -> Result<Vec<Membership>, sqlx::Error> {
    sqlx::query!(
        r#"SELECT o.id, o.name, o.kind AS "kind: OrganisationKind", p.status AS "shopper?: ShopperStatus", m.roles AS "roles: Vec<OrganisationRole>", m.all_sites,
                  ARRAY(SELECT s.site_id FROM membership_sites s
                        WHERE s.organisation_id = m.organisation_id AND s.user_id = m.user_id ORDER BY s.site_id) AS "sites!"
           FROM memberships m JOIN organisations o ON o.id = m.organisation_id LEFT JOIN shoppers p ON p.organisation_id = o.id
           WHERE m.user_id = $1 AND ($2::uuid IS NULL OR o.id = $2) ORDER BY o.name, o.id"#,
        user_id,
        organisation_id,
    )
    .map(|row| Membership {
        organisation_id: row.id,
        organisation_name: row.name,
        kind: row.kind,
        shopper: row.shopper,
        access: stored(row.roles, row.all_sites, row.sites),
    })
    .fetch_all(pool)
    .await
}

pub async fn received_invitations(pool: &PgPool, email: &str) -> Result<Vec<ReceivedInvitation>, sqlx::Error> {
    sqlx::query!(
        r#"SELECT i.id, o.name, i.roles AS "roles: Vec<OrganisationRole>", i.all_sites,
                  ARRAY(SELECT s.site_id FROM invitation_sites s WHERE s.invitation_id = i.id ORDER BY s.site_id) AS "sites!"
           FROM invitations i JOIN organisations o ON o.id = i.organisation_id
           WHERE lower(i.email) = lower($1) ORDER BY o.name, i.id"#,
        email
    )
    .map(|row| ReceivedInvitation {
        id: row.id,
        organisation_name: row.name,
        access: stored(row.roles, row.all_sites, row.sites),
    })
    .fetch_all(pool)
    .await
}

/// The owner comes first.
pub async fn members(pool: &PgPool, organisation_id: Uuid) -> Result<Vec<Member>, sqlx::Error> {
    sqlx::query!(
        r#"SELECT u.id, u.email, u.first_name, u.last_name, m.roles AS "roles: Vec<OrganisationRole>", m.all_sites,
                  ARRAY(SELECT s.site_id FROM membership_sites s
                        WHERE s.organisation_id = m.organisation_id AND s.user_id = m.user_id ORDER BY s.site_id) AS "sites!"
           FROM memberships m JOIN users u ON u.id = m.user_id
           WHERE m.organisation_id = $1 ORDER BY 'owner' = ANY (m.roles) DESC, u.last_name, u.first_name, u.id"#,
        organisation_id
    )
    .map(|row| Member {
        user_id: row.id,
        email: row.email,
        first_name: row.first_name,
        last_name: row.last_name,
        access: stored(row.roles, row.all_sites, row.sites),
    })
    .fetch_all(pool)
    .await
}

pub async fn sent_invitations(pool: &PgPool, organisation_id: Uuid) -> Result<Vec<SentInvitation>, sqlx::Error> {
    sqlx::query!(
        r#"SELECT i.id, i.email, i.roles AS "roles: Vec<OrganisationRole>", i.all_sites,
                  ARRAY(SELECT s.site_id FROM invitation_sites s WHERE s.invitation_id = i.id ORDER BY s.site_id) AS "sites!"
           FROM invitations i WHERE i.organisation_id = $1 ORDER BY lower(i.email)"#,
        organisation_id
    )
    .map(|row| SentInvitation {
        id: row.id,
        email: row.email,
        access: stored(row.roles, row.all_sites, row.sites),
    })
    .fetch_all(pool)
    .await
}

pub async fn is_member_email(pool: &PgPool, organisation_id: Uuid, email: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM memberships m JOIN users u ON u.id = m.user_id
                          WHERE m.organisation_id = $1 AND lower(u.email) = lower($2)) AS "exists!""#,
        organisation_id,
        email
    )
    .fetch_one(pool)
    .await
}
