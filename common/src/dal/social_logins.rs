use super::users::Account;
use crate::model::enums::{Locale, SocialProvider};
use crate::model::phone::Phone;
use sqlx::PgPool;
use uuid::Uuid;

/// What a provider says about the person who signed in. It must vouch for the address.
pub struct SocialProfile<'a> {
    pub provider: SocialProvider,
    pub provider_user_id: &'a str,
    pub email: &'a str,
    pub first_name: &'a str,
    pub last_name: &'a str,
    pub locale: Locale,
}

/// The account this login was linked to earlier.
pub async fn find(pool: &PgPool, provider: SocialProvider, provider_user_id: &str) -> Result<Option<Account>, sqlx::Error> {
    sqlx::query_as!(
        Account,
        r#"SELECT u.id, u.email, u.password_hash, u.first_name, u.last_name, u.locale AS "locale: Locale", u.admin, u.phone AS "phone: Phone", u.auth_version,
                  u.confirmed_at IS NOT NULL AS "confirmed!", u.suspended_at IS NOT NULL AS "suspended!"
           FROM social_logins s JOIN users u ON u.id = s.user_id
           WHERE s.provider = $1 AND s.provider_user_id = $2"#,
        provider as SocialProvider,
        provider_user_id,
    )
    .fetch_optional(pool)
    .await
}

/// Links the login to the account with its address, creating the account if needed.
///
/// Whoever registered an unconfirmed account never proved that the address is theirs, so
/// their password, links and phone number go.
pub async fn link(pool: &PgPool, profile: &SocialProfile<'_>) -> Result<Account, sqlx::Error> {
    let mut transaction = pool.begin().await?;
    let account = sqlx::query_as!(
        Account,
        r#"INSERT INTO users (id, email, first_name, last_name, locale, confirmed_at)
           VALUES ($1, $2, $3, $4, $5, now())
           ON CONFLICT (lower(email)) DO UPDATE
               SET password_hash = CASE WHEN users.confirmed_at IS NULL THEN NULL ELSE users.password_hash END,
                   auth_version = CASE WHEN users.confirmed_at IS NULL THEN users.auth_version + 1 ELSE users.auth_version END,
                   first_name = CASE WHEN users.confirmed_at IS NULL THEN EXCLUDED.first_name ELSE users.first_name END,
                   last_name = CASE WHEN users.confirmed_at IS NULL THEN EXCLUDED.last_name ELSE users.last_name END,
                   phone = CASE WHEN users.confirmed_at IS NULL THEN NULL ELSE users.phone END,
                   phone_verified_at = CASE WHEN users.confirmed_at IS NULL THEN NULL ELSE users.phone_verified_at END,
                   confirmed_at = COALESCE(users.confirmed_at, now())
           RETURNING id, email, password_hash, first_name, last_name, locale AS "locale: Locale", admin, phone AS "phone: Phone", auth_version,
                     confirmed_at IS NOT NULL AS "confirmed!", suspended_at IS NOT NULL AS "suspended!""#,
        Uuid::new_v4(),
        profile.email,
        profile.first_name,
        profile.last_name,
        profile.locale as Locale,
    )
    .fetch_one(&mut *transaction)
    .await?;
    sqlx::query!(
        "INSERT INTO social_logins (provider, provider_user_id, user_id) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
        profile.provider as SocialProvider,
        profile.provider_user_id,
        account.id,
    )
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(account)
}
