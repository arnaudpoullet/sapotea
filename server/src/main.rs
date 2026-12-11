use backtrace::Backtrace;
use common::dal::users;
use leptos::prelude::get_configuration;
use server::services::{Services, required};
use server::{db, is_local_env, router};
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

    let pool = db::connect(&required("DATABASE_URL")).await.expect("failed to connect to the database");
    if is_local_env() {
        // Elsewhere, the deployment migrates before it releases.
        db::MIGRATOR.run(&pool).await.expect("failed to migrate the database");
    }
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => {}
        ["make-admin", email] => {
            let found = users::make_admin(&pool, email).await.expect("failed to update the user");
            println!("{}", if found { "done" } else { "no confirmed account has this email" });
            std::process::exit(if found { 0 } else { 1 });
        }
        _ => {
            eprintln!("usage: server [make-admin <email>]");
            std::process::exit(2);
        }
    }

    let options = get_configuration(None).expect("failed to read the leptos configuration").leptos_options;
    let address = options.site_addr;
    let listener = tokio::net::TcpListener::bind(address).await.expect("failed to bind the listen address");
    tracing::info!("listening on {address}");
    axum::serve(listener, router::build_router(options, Services::from_env(pool))).await.expect("server error");
}
