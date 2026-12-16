use crate::model::enums::OrganisationRole;
use crate::model::organisation::{Member, Membership, OrganisationSummary, ReceivedInvitation, SentInvitation};
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

/// Creates an organisation that waits for its owner to accept.
pub async fn create(pool: &PgPool, id: Uuid, name: &str, owner_email: &str) -> Result<(), sqlx::Error> {
    let mut transaction = pool.begin().await?;
    sqlx::query!("INSERT INTO organisations (id, name) VALUES ($1, $2)", id, name).execute(&mut *transaction).await?;
    invite(&mut *transaction, id, owner_email, OrganisationRole::Owner).await?;
    transaction.commit().await
}

pub async fn list(pool: &PgPool) -> Result<Vec<OrganisationSummary>, sqlx::Error> {
    sqlx::query_as!(
        OrganisationSummary,
        r#"SELECT o.id, o.name,
                  (SELECT u.email FROM memberships m JOIN users u ON u.id = m.user_id
                   WHERE m.organisation_id = o.id AND m.role = 'owner') AS owner_email,
                  (SELECT i.email FROM invitations i WHERE i.organisation_id = o.id AND i.role = 'owner') AS invited_owner_email,
                  (SELECT count(*) FROM memberships m WHERE m.organisation_id = o.id) AS "member_count!"
           FROM organisations o ORDER BY o.name, o.id"#
    )
    .fetch_all(pool)
    .await
}

/// Returns the organisation's name, if it exists.
pub async fn name(pool: &PgPool, id: Uuid) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!("SELECT name FROM organisations WHERE id = $1", id).fetch_optional(pool).await
}

/// Replaces the owner's pending invitation. Returns `false` if it was already accepted.
pub async fn replace_owner_invitation(pool: &PgPool, organisation_id: Uuid, email: &str) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!("UPDATE invitations SET email = $2 WHERE organisation_id = $1 AND role = 'owner'", organisation_id, email)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() == 1)
}

/// Inviting the same address again changes nothing.
pub async fn invite(executor: impl PgExecutor<'_>, organisation_id: Uuid, email: &str, role: OrganisationRole) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO invitations (id, organisation_id, email, role) VALUES ($1, $2, $3, $4) ON CONFLICT (organisation_id, lower(email)) DO NOTHING",
        Uuid::new_v4(),
        organisation_id,
        email,
        role as OrganisationRole,
    )
    .execute(executor)
    .await?;
    Ok(())
}

/// Joins the organisation. The address must be the one invited.
pub async fn accept_invitation(pool: &PgPool, invitation_id: Uuid, user_id: Uuid, email: &str) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        r#"WITH invitation AS (
               DELETE FROM invitations WHERE id = $1 AND lower(email) = lower($3) RETURNING organisation_id, role
           )
           INSERT INTO memberships (organisation_id, user_id, role) SELECT organisation_id, $2, role FROM invitation"#,
        invitation_id,
        user_id,
        email,
    )
    .execute(pool)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Members' invitations only: the owner's belongs to the admin.
pub async fn cancel_invitation(pool: &PgPool, organisation_id: Uuid, invitation_id: Uuid) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!("DELETE FROM invitations WHERE id = $1 AND organisation_id = $2 AND role = 'member'", invitation_id, organisation_id)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() == 1)
}

/// The owner cannot be removed.
pub async fn remove_member(pool: &PgPool, organisation_id: Uuid, user_id: Uuid) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!("DELETE FROM memberships WHERE organisation_id = $1 AND user_id = $2 AND role = 'member'", organisation_id, user_id)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() == 1)
}

pub async fn role(pool: &PgPool, organisation_id: Uuid, user_id: Uuid) -> Result<Option<OrganisationRole>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT role AS "role: OrganisationRole" FROM memberships WHERE organisation_id = $1 AND user_id = $2"#,
        organisation_id,
        user_id
    )
    .fetch_optional(pool)
    .await
}

pub async fn memberships(pool: &PgPool, user_id: Uuid) -> Result<Vec<Membership>, sqlx::Error> {
    sqlx::query_as!(
        Membership,
        r#"SELECT o.id AS organisation_id, o.name AS organisation_name, m.role AS "role: OrganisationRole"
           FROM memberships m JOIN organisations o ON o.id = m.organisation_id
           WHERE m.user_id = $1 ORDER BY o.name, o.id"#,
        user_id
    )
    .fetch_all(pool)
    .await
}

pub async fn received_invitations(pool: &PgPool, email: &str) -> Result<Vec<ReceivedInvitation>, sqlx::Error> {
    sqlx::query_as!(
        ReceivedInvitation,
        r#"SELECT i.id, o.name AS organisation_name, i.role AS "role: OrganisationRole"
           FROM invitations i JOIN organisations o ON o.id = i.organisation_id
           WHERE lower(i.email) = lower($1) ORDER BY o.name, i.id"#,
        email
    )
    .fetch_all(pool)
    .await
}

pub async fn members(pool: &PgPool, organisation_id: Uuid) -> Result<Vec<Member>, sqlx::Error> {
    sqlx::query_as!(
        Member,
        r#"SELECT u.id AS user_id, u.email, u.first_name, u.last_name, m.role AS "role: OrganisationRole"
           FROM memberships m JOIN users u ON u.id = m.user_id
           WHERE m.organisation_id = $1 ORDER BY m.role, u.last_name, u.first_name, u.id"#,
        organisation_id
    )
    .fetch_all(pool)
    .await
}

pub async fn sent_invitations(pool: &PgPool, organisation_id: Uuid) -> Result<Vec<SentInvitation>, sqlx::Error> {
    sqlx::query_as!(SentInvitation, "SELECT id, email FROM invitations WHERE organisation_id = $1 ORDER BY lower(email)", organisation_id)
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
