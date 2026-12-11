//! The encrypted session cookie. It only says who signed in: whether they still may, and
//! what they may do, is read from the database on each request.

use super::token::now_secs;
use axum::http::HeaderMap;
use axum_extra::extract::cookie::{Cookie, Key, PrivateCookieJar, SameSite};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const COOKIE_NAME: &str = "session";
const LIFETIME_SECS: u64 = 7 * 24 * 60 * 60;
/// Renewing at most daily keeps most responses free of cookies.
const RENEW_AFTER_SECS: u64 = 24 * 60 * 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claims {
    pub user_id: Uuid,
    pub auth_version: i32,
    issued_at: u64,
}

impl Claims {
    pub fn new(user_id: Uuid, auth_version: i32) -> Self {
        Self {
            user_id,
            auth_version,
            issued_at: now_secs(),
        }
    }

    fn age(&self) -> u64 {
        now_secs().saturating_sub(self.issued_at)
    }

    pub fn should_renew(&self) -> bool {
        self.age() >= RENEW_AFTER_SECS
    }
}

pub fn jar(headers: &HeaderMap, key: &Key) -> PrivateCookieJar {
    PrivateCookieJar::from_headers(headers, key.clone())
}

pub fn read(jar: &PrivateCookieJar) -> Option<Claims> {
    let claims: Claims = serde_json::from_str(jar.get(COOKIE_NAME)?.value()).ok()?;
    (claims.age() < LIFETIME_SECS).then_some(claims)
}

pub fn start(jar: PrivateCookieJar, claims: &Claims) -> PrivateCookieJar {
    let value = serde_json::to_string(claims).expect("claims are serializable");
    let cookie = Cookie::build((COOKIE_NAME, value))
        .http_only(true)
        .secure(true)
        .path("/")
        // Strict would withhold the cookie from someone arriving through an email link.
        .same_site(SameSite::Lax)
        .max_age(std::time::Duration::from_secs(LIFETIME_SECS).try_into().expect("the lifetime is in range"));
    jar.add(cookie)
}

pub fn end(jar: PrivateCookieJar) -> PrivateCookieJar {
    jar.remove(Cookie::build(COOKIE_NAME).path("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::header::{COOKIE, SET_COOKIE};
    use axum::response::IntoResponse;

    fn round_trip(claims: &Claims) -> (String, Option<Claims>) {
        let key = Key::from(&[7; 64]);
        let response = start(PrivateCookieJar::new(key.clone()), claims).into_response();
        let cookie = response.headers()[SET_COOKIE].to_str().unwrap().to_owned();
        let headers = HeaderMap::from_iter([(COOKIE, cookie.split(';').next().unwrap().parse().unwrap())]);
        (cookie, read(&jar(&headers, &key)))
    }

    #[test]
    fn the_cookie_is_protected() {
        let claims = Claims::new(Uuid::new_v4(), 0);
        let (cookie, read) = round_trip(&claims);
        assert_eq!(read, Some(claims));
        for attribute in ["HttpOnly", "Secure", "SameSite=Lax", "Path=/", "Max-Age=604800"] {
            assert!(cookie.contains(attribute), "{cookie}");
        }
    }

    #[test]
    fn an_old_cookie_is_renewed_then_refused() {
        let aged = |secs| Claims {
            user_id: Uuid::nil(),
            auth_version: 0,
            issued_at: now_secs() - secs,
        };
        assert!(!aged(RENEW_AFTER_SECS - 60).should_renew());
        assert!(aged(RENEW_AFTER_SECS).should_renew());
        assert!(round_trip(&aged(LIFETIME_SECS - 60)).1.is_some());
        assert!(round_trip(&aged(LIFETIME_SECS)).1.is_none());
    }
}
