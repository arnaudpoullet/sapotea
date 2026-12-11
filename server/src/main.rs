use backtrace::Backtrace;
use leptos::prelude::get_configuration;
use server::{is_local_env, router};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::prelude::*;

const DEFAULT_LOG_FILTER: &str = "server=info,app=info,common=info";

fn setup_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(DEFAULT_LOG_FILTER));
    let registry = tracing_subscriber::registry().with(filter);
    if is_local_env() {
        registry.with(tracing_subscriber::fmt::layer()).init();
    } else {
        registry.with(tracing_stackdriver::layer()).init();
    }
    std::panic::set_hook(Box::new(|info| {
        tracing::error!(action = "server.panic", "{info}\n{:?}", Backtrace::new());
    }));
}

#[tokio::main]
async fn main() {
    // A missing .env is normal: deployed environments set their variables directly.
    dotenvy::dotenv().ok();
    setup_logging();

    let options = get_configuration(None).expect("failed to read the leptos configuration").leptos_options;
    let address = options.site_addr;
    let listener = tokio::net::TcpListener::bind(address).await.expect("failed to bind the listen address");
    tracing::info!("listening on {address}");
    axum::serve(listener, router::build_router(options)).await.expect("server error");
}
