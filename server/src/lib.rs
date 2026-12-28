pub mod audit;
pub mod auth;
pub mod codes;
pub mod db;
pub mod delivery_code;
pub mod email;
pub mod error;
pub mod handlers;
pub mod notifications;
pub mod observe;
pub mod outbox;
pub mod payments;
pub mod ratelimit;
pub mod router;
pub mod security;
pub mod services;
pub mod tracking;
pub mod whatsapp;

rust_i18n::i18n!("locales", fallback = "fr");

const LOCAL_ENV: &str = "local";

const STAGING_ENV: &str = "staging";

/// Whether this server only holds test data. Opt-in, like the local mode, which is one too.
pub fn is_test_env() -> bool {
    is_local_env() || std::env::var("ENV").as_deref() == Ok(STAGING_ENV)
}

/// Local mode is opt-in, so a missing variable fails safe towards production.
pub fn is_local_env() -> bool {
    std::env::var("ENV").as_deref() == Ok(LOCAL_ENV)
}
