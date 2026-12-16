#[cfg(feature = "wasm")]
pub mod client;
#[cfg(feature = "server")]
pub mod dal;
pub mod model;
pub mod routes;
