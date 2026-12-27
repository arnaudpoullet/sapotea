#[cfg(feature = "wasm")]
pub mod client;
#[cfg(feature = "server")]
pub mod dal;
pub mod format;
pub mod model;
pub mod routes;
