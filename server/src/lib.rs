pub mod audit;
pub mod auth;
pub mod codes;
pub mod db;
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
pub mod whatsapp;

rust_i18n::i18n!("locales", fallback = "fr");

const LOCAL_ENV: &str = "local";

/// Local mode is opt-in, so a missing variable fails safe towards production.
pub fn is_local_env() -> bool {
    std::env::var("ENV").as_deref() == Ok(LOCAL_ENV)
}
