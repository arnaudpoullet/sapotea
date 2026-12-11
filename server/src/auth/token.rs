//! Signed links sent by email.

use jsonwebtoken::{DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

/// Stops a token made for one thing from being used for another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    ConfirmEmail,
    ResetPassword,
}

impl Purpose {
    fn lifetime(self) -> Duration {
        match self {
            // Long enough for someone who reads their email in the evening.
            Self::ConfirmEmail => Duration::from_secs(24 * 60 * 60),
            Self::ResetPassword => Duration::from_secs(15 * 60),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TokenClaims {
    #[serde(rename = "sub")]
    pub user_id: Uuid,
    pub auth_version: i32,
    purpose: Purpose,
    exp: u64,
}

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).expect("the clock is after 1970").as_secs()
}

pub fn issue(secret: &[u8], purpose: Purpose, user_id: Uuid, auth_version: i32) -> String {
    let claims = TokenClaims {
        user_id,
        auth_version,
        purpose,
        exp: now_secs() + purpose.lifetime().as_secs(),
    };
    encode(&Header::default(), &claims, &EncodingKey::from_secret(secret).expect("the secret is long enough")).expect("claims are serializable")
}

pub fn verify(secret: &[u8], purpose: Purpose, token: &str) -> Option<TokenClaims> {
    let key = DecodingKey::from_secret(secret).expect("the secret is long enough");
    let claims = decode::<TokenClaims>(token, &key, &Validation::default()).ok()?.claims;
    (claims.purpose == purpose).then_some(claims)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &[u8] = b"a secret of at least thirty-two bytes";

    #[test]
    fn a_token_only_serves_its_purpose() {
        let user_id = Uuid::new_v4();
        let token = issue(SECRET, Purpose::ConfirmEmail, user_id, 3);
        let claims = verify(SECRET, Purpose::ConfirmEmail, &token).unwrap();
        assert_eq!((claims.user_id, claims.auth_version), (user_id, 3));
        assert!(verify(SECRET, Purpose::ResetPassword, &token).is_none());
        assert!(verify(b"other secret of at least thirty-two bytes", Purpose::ConfirmEmail, &token).is_none());
    }

    #[test]
    fn a_token_expires() {
        let claims = TokenClaims {
            user_id: Uuid::nil(),
            auth_version: 0,
            purpose: Purpose::ConfirmEmail,
            exp: now_secs() - 3600,
        };
        let token = encode(&Header::default(), &claims, &EncodingKey::from_secret(SECRET).unwrap()).unwrap();
        assert!(verify(SECRET, Purpose::ConfirmEmail, &token).is_none());
    }
}
