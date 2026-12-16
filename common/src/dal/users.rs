use crate::model::auth::AuthUser;
use crate::model::enums::Locale;
use sqlx::PgPool;
use uuid::Uuid;

pub struct NewUser<'a> {
    pub id: Uuid,
    pub email: &'a str,
    pub password_hash: &'a str,
    pub first_name: &'a str,
    pub last_name: &'a str,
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
            ..
        } = account;
        Self {
            id,
            email,
            first_name,
            last_name,
            locale,
            admin,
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
        r#"INSERT INTO users (id, email, password_hash, first_name, last_name, locale)
           VALUES ($1, $2, $3, $4, $5, $6)
           ON CONFLICT (lower(email)) DO UPDATE
               SET password_hash = EXCLUDED.password_hash,
                   first_name = EXCLUDED.first_name,
                   last_name = EXCLUDED.last_name,
                   locale = EXCLUDED.locale,
                   auth_version = users.auth_version + 1
               WHERE users.confirmed_at IS NULL
           RETURNING id, auth_version"#,
        user.id,
        user.email,
        user.password_hash,
        user.first_name,
        user.last_name,
        user.locale as Locale,
    )
    .fetch_optional(pool)
    .await
}

pub async fn find_by_email(pool: &PgPool, email: &str) -> Result<Option<Account>, sqlx::Error> {
    sqlx::query_as!(
        Account,
        r#"SELECT id, email, password_hash, first_name, last_name, locale AS "locale: Locale", admin, auth_version,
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
        r#"SELECT id, email, first_name, last_name, locale AS "locale: Locale", admin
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
/// The link proves who owns the address, so it also confirms the account.
pub async fn reset_password(pool: &PgPool, id: Uuid, auth_version: i32, password_hash: &str) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        r#"UPDATE users
           SET password_hash = $3, auth_version = auth_version + 1, confirmed_at = COALESCE(confirmed_at, now())
           WHERE id = $1 AND auth_version = $2"#,
        id,
        auth_version,
        password_hash,
    )
    .execute(pool)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Returns whether a confirmed account has this address.
pub async fn make_admin(pool: &PgPool, email: &str) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!("UPDATE users SET admin = true WHERE lower(email) = lower($1) AND confirmed_at IS NOT NULL", email)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() == 1)
}
