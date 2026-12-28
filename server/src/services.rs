use crate::auth::scheduler::Scheduler;
use crate::auth::social::Social;
use crate::email::Mailer;
use crate::payments::Payments;
use crate::tracking::Tracking;
use crate::whatsapp::WhatsApp;
use crate::{is_local_env, is_test_env};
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
    /// Who may start scheduled tasks. Without it, nobody.
    pub scheduler: Option<Arc<Scheduler>>,
    pub social: Arc<Social>,
    /// Without it, phone numbers cannot be verified.
    pub whatsapp: Option<Arc<WhatsApp>>,
    /// Without it, nobody can pay.
    pub payments: Option<Arc<Payments>>,
    /// Without it, nobody follows the parcels that shops send, but their links still work.
    pub tracking: Option<Arc<Tracking>>,
    /// Whether an admin may pretend that money or a parcel arrived. Never in production.
    pub is_test: bool,
}

impl Services {
    pub fn from_env(pool: PgPool) -> Self {
        let cookie_key = hex::decode(required("COOKIE_KEY")).expect("COOKIE_KEY must be hexadecimal");
        let token_secret = required("JWT_SECRET");
        assert!(token_secret.len() >= MIN_TOKEN_SECRET_BYTES, "JWT_SECRET must be at least {MIN_TOKEN_SECRET_BYTES} bytes");
        let base_url: Arc<str> = required("BASE_URL").trim_end_matches('/').into();
        let scheduler = Scheduler::from_env(&base_url).map(Arc::new);
        if scheduler.is_none() && !is_local_env() {
            tracing::error!(action = "scheduler.configure", "SCHEDULER_SERVICE_ACCOUNT is not set: no email will be sent");
        }
        Self {
            pool,
            cookie_key: Key::try_from(cookie_key.as_slice()).expect("COOKIE_KEY must be at least 64 bytes"),
            token_secret: token_secret.into_bytes().into(),
            base_url,
            mailer: Mailer::from_env(),
            scheduler,
            social: Arc::new(Social::from_env()),
            whatsapp: WhatsApp::from_env().map(Arc::new),
            payments: Payments::from_env(is_test_env()).map(Arc::new),
            tracking: Tracking::from_env(is_test_env()).map(Arc::new),
            is_test: is_test_env(),
        }
    }
}

pub fn required(name: &str) -> String {
    env::var(name).ok().filter(|value| !value.is_empty()).unwrap_or_else(|| panic!("{name} must be set"))
}
