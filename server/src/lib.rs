pub mod handlers;
pub mod observe;
pub mod router;

const LOCAL_ENV: &str = "local";

/// Local mode is opt-in, so a missing variable fails safe towards production.
pub fn is_local_env() -> bool {
    std::env::var("ENV").as_deref() == Ok(LOCAL_ENV)
}
