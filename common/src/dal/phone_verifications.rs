//! Codes that users send us on WhatsApp to prove that a phone number is theirs.

use crate::model::enums::Locale;
use crate::model::phone::Phone;
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

/// Returns the code to send: the user's earlier one while it lasts at least 5 more minutes, so
/// that every page they opened works, or else `new_code`.
pub async fn start(executor: impl PgExecutor<'_>, user_id: Uuid, new_code: &str) -> Result<String, sqlx::Error> {
    sqlx::query_scalar!(
        "INSERT INTO phone_verifications AS earlier (user_id, code, expires_at) VALUES ($1, $2, now() + interval '15 minutes')
         ON CONFLICT (user_id) DO UPDATE SET
             code = CASE WHEN earlier.expires_at >= now() + interval '5 minutes' THEN earlier.code ELSE EXCLUDED.code END,
             expires_at = CASE WHEN earlier.expires_at >= now() + interval '5 minutes' THEN earlier.expires_at ELSE EXCLUDED.expires_at END
         RETURNING code",
        user_id,
        new_code
    )
    .fetch_one(executor)
    .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Verified,
    /// The user typed another number, or none.
    OtherNumber,
    /// Another account has verified this number.
    Taken,
}

/// What happened with a code, and whose it is.
pub struct Attempt {
    pub user_id: Uuid,
    pub email: String,
    pub locale: Locale,
    pub outcome: Outcome,
}

/// Verifies the number that a code came from, if its user typed that number and no other account
/// has verified it. Otherwise changes nothing. Returns `None` if the code is unknown, used or expired.
/// If two accounts verify a number at the same moment, the unique index makes one of them fail.
pub async fn complete(connection: &mut PgConnection, code: &str, sender: &Phone) -> Result<Option<Attempt>, sqlx::Error> {
    // Locks the user first, as `users::set_phone` does.
    let found = sqlx::query!(
        r#"SELECT u.id, u.email, u.locale AS "locale: Locale", u.phone IS NOT DISTINCT FROM $2 AS "matches!",
                  EXISTS (SELECT 1 FROM users o WHERE o.id <> u.id AND o.phone = $2 AND o.phone_verified_at IS NOT NULL) AS "taken!"
           FROM phone_verifications v JOIN users u ON u.id = v.user_id
           WHERE v.code = $1 AND v.expires_at > now()
           FOR NO KEY UPDATE OF u"#,
        code,
        sender.as_str(),
    )
    .fetch_optional(&mut *connection)
    .await?;
    let Some(user) = found else {
        return Ok(None);
    };
    let outcome = match (user.matches, user.taken) {
        (false, _) => Outcome::OtherNumber,
        (true, true) => Outcome::Taken,
        (true, false) => Outcome::Verified,
    };
    if outcome == Outcome::Verified {
        let used = sqlx::query!("DELETE FROM phone_verifications WHERE code = $1", code).execute(&mut *connection).await?;
        if used.rows_affected() == 0 {
            // The same message arrived twice at once.
            return Ok(None);
        }
        sqlx::query!("UPDATE users SET phone_verified_at = now() WHERE id = $1", user.id).execute(connection).await?;
    }
    Ok(Some(Attempt {
        user_id: user.id,
        email: user.email,
        locale: user.locale,
        outcome,
    }))
}
