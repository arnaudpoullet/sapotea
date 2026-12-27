use crate::model::auth::AuthUser;
use crate::model::enums::Locale;
use crate::model::phone::Phone;
use sqlx::{PgConnection, PgExecutor, PgPool};
use uuid::Uuid;

pub struct NewUser<'a> {
    pub id: Uuid,
    pub email: &'a str,
    pub password_hash: &'a str,
    pub first_name: &'a str,
    pub last_name: &'a str,
    pub phone: &'a Phone,
    pub locale: Locale,
}

/// What signing in and sending account emails need to know.
#[derive(Debug, Clone)]
pub struct Account {
    pub id: Uuid,
    pub email: String,
    pub password_hash: Option<String>,
    pub first_name: String,
    pub last_name: String,
    pub locale: Locale,
    pub admin: bool,
    pub phone: Option<Phone>,
    pub auth_version: i32,
    pub confirmed: bool,
    pub suspended: bool,
}

impl From<Account> for AuthUser {
    fn from(account: Account) -> Self {
        let Account {
            id,
            email,
            first_name,
            last_name,
            locale,
            admin,
            phone,
            ..
        } = account;
        Self {
            id,
            email,
            first_name,
            last_name,
            locale,
            admin,
            phone,
        }
    }
}

/// Identifies whom an emailed link is for.
pub struct TokenSubject {
    pub id: Uuid,
    pub auth_version: i32,
}

/// Creates an account, or replaces one that was never confirmed. Replacing it revokes its
/// earlier links, so a link can only ever confirm the password it was sent with.
/// Returns `None` when a confirmed account has this address.
pub async fn register(pool: &PgPool, user: &NewUser<'_>) -> Result<Option<TokenSubject>, sqlx::Error> {
    sqlx::query_as!(
        TokenSubject,
        r#"INSERT INTO users (id, email, password_hash, first_name, last_name, locale, phone)
           VALUES ($1, $2, $3, $4, $5, $6, $7)
           ON CONFLICT (lower(email)) DO UPDATE
               SET password_hash = EXCLUDED.password_hash,
                   first_name = EXCLUDED.first_name,
                   last_name = EXCLUDED.last_name,
                   locale = EXCLUDED.locale,
                   phone = EXCLUDED.phone,
                   phone_verified_at = NULL,
                   auth_version = users.auth_version + 1
               WHERE users.confirmed_at IS NULL
           RETURNING id, auth_version"#,
        user.id,
        user.email,
        user.password_hash,
        user.first_name,
        user.last_name,
        user.locale as Locale,
        user.phone.as_str(),
    )
    .fetch_optional(pool)
    .await
}

pub async fn find_by_email(pool: &PgPool, email: &str) -> Result<Option<Account>, sqlx::Error> {
    sqlx::query_as!(
        Account,
        r#"SELECT id, email, password_hash, first_name, last_name, locale AS "locale: Locale", admin, phone AS "phone: Phone", auth_version,
                  confirmed_at IS NOT NULL AS "confirmed!", suspended_at IS NOT NULL AS "suspended!"
           FROM users WHERE lower(email) = lower($1)"#,
        email,
    )
    .fetch_optional(pool)
    .await
}

/// The user behind a session, unless it was revoked or the account suspended.
pub async fn find_for_session(pool: &PgPool, id: Uuid, auth_version: i32) -> Result<Option<AuthUser>, sqlx::Error> {
    sqlx::query_as!(
        AuthUser,
        r#"SELECT id, email, first_name, last_name, locale AS "locale: Locale", admin, phone AS "phone: Phone"
           FROM users WHERE id = $1 AND auth_version = $2 AND confirmed_at IS NOT NULL AND suspended_at IS NULL"#,
        id,
        auth_version,
    )
    .fetch_optional(pool)
    .await
}

/// Returns whether the link was still valid. Confirming twice is harmless.
pub async fn confirm(pool: &PgPool, id: Uuid, auth_version: i32) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!("UPDATE users SET confirmed_at = COALESCE(confirmed_at, now()) WHERE id = $1 AND auth_version = $2", id, auth_version)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() == 1)
}

/// Sets the password and revokes every session and link, including the one used.
/// The link proves who owns the address, so it also confirms the account. Whoever registered an
/// unconfirmed one may be someone else, so their phone number goes.
pub async fn reset_password(pool: &PgPool, id: Uuid, auth_version: i32, password_hash: &str) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        r#"UPDATE users
           SET password_hash = $3, auth_version = auth_version + 1, confirmed_at = COALESCE(confirmed_at, now()),
               phone = CASE WHEN confirmed_at IS NULL THEN NULL ELSE phone END,
               phone_verified_at = CASE WHEN confirmed_at IS NULL THEN NULL ELSE phone_verified_at END
           WHERE id = $1 AND auth_version = $2"#,
        id,
        auth_version,
        password_hash,
    )
    .execute(pool)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// The new number is unverified, and a code made for the earlier one stops working.
/// Returns `false`, and changes nothing, if the user has it already.
pub async fn set_phone(connection: &mut PgConnection, user_id: Uuid, phone: &Phone) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "UPDATE users SET phone = $2, phone_verified_at = NULL WHERE id = $1 AND phone IS DISTINCT FROM $2",
        user_id,
        phone.as_str()
    )
    .execute(&mut *connection)
    .await?;
    if result.rows_affected() == 0 {
        return Ok(false);
    }
    sqlx::query!("DELETE FROM phone_verifications WHERE user_id = $1", user_id).execute(connection).await?;
    Ok(true)
}

/// Lets another account verify this number. Returns the user who had verified it.
pub async fn release_phone(executor: impl PgExecutor<'_>, phone: &Phone) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "UPDATE users SET phone_verified_at = NULL WHERE phone = $1 AND phone_verified_at IS NOT NULL RETURNING id",
        phone.as_str()
    )
    .fetch_optional(executor)
    .await
}

pub struct Contact {
    pub email: String,
    pub first_name: String,
    pub locale: Locale,
}

pub async fn contact(executor: impl PgExecutor<'_>, user_id: Uuid) -> Result<Option<Contact>, sqlx::Error> {
    sqlx::query_as!(
        Contact,
        r#"SELECT email, first_name, locale AS "locale: Locale" FROM users WHERE id = $1 AND suspended_at IS NULL"#,
        user_id
    )
    .fetch_optional(executor)
    .await
}

/// Whether someone is an admin, and whether they are suspended.
pub struct Standing {
    pub admin: bool,
    pub suspended: bool,
}

/// Locks the account until the transaction ends.
pub async fn lock_standing(executor: impl PgExecutor<'_>, user_id: Uuid) -> Result<Option<Standing>, sqlx::Error> {
    sqlx::query_as!(
        Standing,
        r#"SELECT admin, suspended_at IS NOT NULL AS "suspended!" FROM users WHERE id = $1 FOR NO KEY UPDATE"#,
        user_id
    )
    .fetch_optional(executor)
    .await
}

/// Suspending takes effect at once, on open sessions too.
pub async fn set_suspended(executor: impl PgExecutor<'_>, user_id: Uuid, suspended: bool) -> Result<(), sqlx::Error> {
    sqlx::query!("UPDATE users SET suspended_at = CASE WHEN $2 THEN now() END WHERE id = $1", user_id, suspended)
        .execute(executor)
        .await?;
    Ok(())
}

/// The user's number, and whether it is verified.
pub async fn phone(executor: impl PgExecutor<'_>, user_id: Uuid) -> Result<(Option<Phone>, bool), sqlx::Error> {
    let row = sqlx::query!(r#"SELECT phone AS "phone: Phone", phone_verified_at IS NOT NULL AS "verified!" FROM users WHERE id = $1"#, user_id)
        .fetch_one(executor)
        .await?;
    Ok((row.phone, row.verified))
}

/// Returns whether a confirmed account has this address.
pub async fn make_admin(pool: &PgPool, email: &str) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!("UPDATE users SET admin = true WHERE lower(email) = lower($1) AND confirmed_at IS NOT NULL", email)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() == 1)
}
