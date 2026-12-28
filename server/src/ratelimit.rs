use crate::error::ApiError;
use crate::fail;
use crate::services::Services;
use axum::http::HeaderMap;
use common::dal::rate_limits;
use common::model::error::ErrorCode;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use std::net::IpAddr;
use uuid::Uuid;

#[derive(Clone, Copy)]
struct Limit {
    bucket: &'static str,
    max: i32,
    window_secs: i32,
}

const QUARTER_HOUR: i32 = 15 * 60;
const HOUR: i32 = 60 * 60;

const LOGIN_FAILURES_PER_EMAIL: Limit = Limit {
    bucket: "login-email",
    max: 10,
    window_secs: QUARTER_HOUR,
};
const LOGINS_PER_IP: Limit = Limit {
    bucket: "login-ip",
    max: 50,
    window_secs: QUARTER_HOUR,
};
const MAILS_PER_EMAIL: Limit = Limit {
    bucket: "mail-email",
    max: 5,
    window_secs: HOUR,
};
const MAILS_PER_IP: Limit = Limit {
    bucket: "mail-ip",
    max: 30,
    window_secs: HOUR,
};

const FORWARDS_PER_SENDER: Limit = Limit {
    bucket: "forward-sender",
    max: 10,
    window_secs: HOUR,
};

/// Each suggestion calls the tracking provider.
const TRACKING_CARRIERS_PER_SHOPPER: Limit = Limit {
    bucket: "tracking-carriers",
    max: 60,
    window_secs: HOUR,
};

/// Call before checking a password.
pub async fn check_login(services: &Services, headers: &HeaderMap, email: &str) -> Result<(), ApiError> {
    if let Some(ip) = client_ip(headers) {
        count(services, LOGINS_PER_IP, &ip.to_string()).await?;
    }
    let hash = key_hash(services, &email.to_lowercase());
    let failures = rate_limits::current(&services.pool, LOGIN_FAILURES_PER_EMAIL.bucket, &hash, LOGIN_FAILURES_PER_EMAIL.window_secs)
        .await
        .map_err(|error| fail!("ratelimit.current", error))?;
    refuse_if(failures >= LOGIN_FAILURES_PER_EMAIL.max)
}

/// The password was wrong. Successes are not counted.
pub async fn record_login_failure(services: &Services, email: &str) -> Result<(), ApiError> {
    hit(services, LOGIN_FAILURES_PER_EMAIL, &email.to_lowercase()).await.map(|_| ())
}

/// Call before anything that sends an email, whether or not the address has an account.
pub async fn check_mail(services: &Services, headers: &HeaderMap, email: &str) -> Result<(), ApiError> {
    if let Some(ip) = client_ip(headers) {
        count(services, MAILS_PER_IP, &ip.to_string()).await?;
    }
    count(services, MAILS_PER_EMAIL, &email.to_lowercase()).await
}

/// Whether to forward one more message from this sender to support.
pub async fn allows_forwarding(services: &Services, sender: &str) -> Result<bool, ApiError> {
    Ok(hit(services, FORWARDS_PER_SENDER, sender).await? <= FORWARDS_PER_SENDER.max)
}

/// Call before asking the tracking provider which companies may carry a number.
pub async fn check_tracking_carriers(services: &Services, shopper_id: Uuid) -> Result<(), ApiError> {
    count(services, TRACKING_CARRIERS_PER_SHOPPER, &shopper_id.to_string()).await
}

async fn count(services: &Services, limit: Limit, key: &str) -> Result<(), ApiError> {
    refuse_if(hit(services, limit, key).await? > limit.max)
}

async fn hit(services: &Services, limit: Limit, key: &str) -> Result<i32, ApiError> {
    let hits = rate_limits::hit(&services.pool, limit.bucket, &key_hash(services, key), limit.window_secs)
        .await
        .map_err(|error| fail!("ratelimit.hit", error))?;
    if hits == 1 {
        rate_limits::prune(&services.pool).await.map_err(|error| fail!("ratelimit.prune", error))?;
    }
    Ok(hits)
}

fn refuse_if(refused: bool) -> Result<(), ApiError> {
    if refused { Err(ErrorCode::TooManyRequests.into()) } else { Ok(()) }
}

/// Keyed, so that hashing every possible IP address does not reverse it.
fn key_hash(services: &Services, key: &str) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(&services.token_secret).expect("HMAC accepts any key length");
    mac.update(b"rate-limit\0");
    mac.update(key.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

/// Cloud Run appends the caller's address. Anything before it was sent by the client.
fn client_ip(headers: &HeaderMap) -> Option<IpAddr> {
    headers.get_all("x-forwarded-for").iter().next_back()?.to_str().ok()?.rsplit(',').next()?.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::client_ip;
    use axum::http::HeaderMap;

    #[test]
    fn only_the_last_forwarded_address_is_trusted() {
        let mut headers = HeaderMap::new();
        assert_eq!(client_ip(&headers), None);
        headers.insert("x-forwarded-for", "6.6.6.6, 203.0.113.9".parse().unwrap());
        assert_eq!(client_ip(&headers).unwrap().to_string(), "203.0.113.9");
        headers.insert("x-forwarded-for", "203.0.113.9, garbage".parse().unwrap());
        assert_eq!(client_ip(&headers), None);
    }
}
