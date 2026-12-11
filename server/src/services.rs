use crate::auth::social::Social;
use crate::email::{Email, Mailer};
use crate::observe;
use axum_extra::extract::cookie::Key;
use sqlx::PgPool;
use std::env;
use std::sync::Arc;

const MIN_TOKEN_SECRET_BYTES: usize = 32;

/// Everything handlers share. Cheap to clone.
#[derive(Clone)]
pub struct Services {
    pub pool: PgPool,
    pub cookie_key: Key,
    pub token_secret: Arc<[u8]>,
    /// Public origin, without a trailing slash.
    pub base_url: Arc<str>,
    pub mailer: Mailer,
    pub social: Arc<Social>,
}

impl Services {
    pub fn from_env(pool: PgPool) -> Self {
        let cookie_key = hex::decode(required("COOKIE_KEY")).expect("COOKIE_KEY must be hexadecimal");
        let token_secret = required("JWT_SECRET");
        assert!(token_secret.len() >= MIN_TOKEN_SECRET_BYTES, "JWT_SECRET must be at least {MIN_TOKEN_SECRET_BYTES} bytes");
        Self {
            pool,
            cookie_key: Key::try_from(cookie_key.as_slice()).expect("COOKIE_KEY must be at least 64 bytes"),
            token_secret: token_secret.into_bytes().into(),
            base_url: required("BASE_URL").trim_end_matches('/').into(),
            mailer: Mailer::from_env(),
            social: Arc::new(Social::from_env()),
        }
    }
}

impl Services {
    /// Lets a handler answer without waiting for the email.
    pub fn send_in_background(&self, email: Email) {
        let mailer = self.mailer.clone();
        observe::spawn(async move { mailer.send(email).await });
    }
}

pub fn required(name: &str) -> String {
    env::var(name).ok().filter(|value| !value.is_empty()).unwrap_or_else(|| panic!("{name} must be set"))
}
