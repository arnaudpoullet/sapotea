//! Proves that a request comes from our Cloud Scheduler, which signs it with a Google OIDC token.

use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use reqwest::Client;
use serde::Deserialize;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

const GOOGLE_CERTS_URL: &str = "https://www.googleapis.com/oauth2/v3/certs";
const ISSUERS: [&str; 2] = ["https://accounts.google.com", "accounts.google.com"];
const TIMEOUT: Duration = Duration::from_secs(10);
/// Google replaces its keys every few days, and announces them ahead.
const KEYS_LIFETIME: Duration = Duration::from_secs(60 * 60);
/// Stops forged tokens from making us fetch the keys over and over.
const MIN_FETCH_INTERVAL: Duration = Duration::from_secs(60);

pub struct Scheduler {
    client: Client,
    certs_url: String,
    audience: String,
    service_account: String,
    keys: Mutex<Option<(Instant, JwkSet)>>,
}

#[derive(Deserialize)]
struct SchedulerClaims {
    email: String,
    email_verified: bool,
}

impl Scheduler {
    /// `audience` is our public origin: a token made for another service is refused.
    pub fn new(certs_url: &str, audience: &str, service_account: &str) -> Self {
        Self {
            client: Client::builder().timeout(TIMEOUT).build().expect("the HTTP client is valid"),
            certs_url: certs_url.into(),
            audience: audience.into(),
            service_account: service_account.into(),
            keys: Mutex::default(),
        }
    }

    pub fn from_env(base_url: &str) -> Option<Self> {
        let account = std::env::var("SCHEDULER_SERVICE_ACCOUNT").ok().filter(|value| !value.is_empty())?;
        Some(Self::new(GOOGLE_CERTS_URL, base_url, &account))
    }

    /// Fails only if Google's keys cannot be fetched.
    pub async fn accepts(&self, token: &str) -> Result<bool, reqwest::Error> {
        let Some(key_id) = decode_header(token).ok().and_then(|header| header.kid) else {
            return Ok(false);
        };
        let Some(key) = self.key(&key_id).await? else {
            return Ok(false);
        };
        // The algorithm is ours to choose, never the token's.
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_audience(&[&self.audience]);
        validation.set_issuer(&ISSUERS);
        validation.set_required_spec_claims(&["exp", "aud", "iss"]);
        let claims = decode::<SchedulerClaims>(token, &key, &validation).map(|token| token.claims);
        Ok(claims.is_ok_and(|claims| claims.email_verified && claims.email == self.service_account))
    }

    async fn key(&self, id: &str) -> Result<Option<DecodingKey>, reqwest::Error> {
        let mut cache = self.keys.lock().await;
        let stale = match &*cache {
            None => true,
            Some((fetched, keys)) => {
                let age = fetched.elapsed();
                age >= KEYS_LIFETIME || (keys.find(id).is_none() && age >= MIN_FETCH_INTERVAL)
            }
        };
        if stale {
            let keys = self.client.get(&self.certs_url).send().await?.error_for_status()?.json().await?;
            *cache = Some((Instant::now(), keys));
        }
        let jwk = cache.as_ref().and_then(|(_, keys)| keys.find(id));
        Ok(jwk.and_then(|jwk| DecodingKey::from_jwk(jwk).ok()))
    }
}
