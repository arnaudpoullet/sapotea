use backtrace::Backtrace;
use common::dal::users;
use leptos::prelude::{LeptosOptions, get_configuration};
use server::handlers::requests;
use server::services::{Services, required};
use server::{db, is_local_env, observe, outbox, router};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::watch;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::prelude::*;

const DEFAULT_LOG_FILTER: &str = "server=info,app=info,common=info";
/// Cloud Run kills the server 10 seconds after asking it to stop.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(8);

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
        ["migrate"] => {
            db::MIGRATOR.run(&pool).await.expect("failed to migrate the database");
            std::process::exit(0);
        }
        ["make-admin", email] => {
            let found = users::make_admin(&pool, email).await.expect("failed to update the user");
            println!("{}", if found { "done" } else { "no confirmed account has this email" });
            std::process::exit(if found { 0 } else { 1 });
        }
        _ => {
            eprintln!("usage: server [migrate | make-admin <email>]");
            std::process::exit(2);
        }
    }

    let options = get_configuration(None).expect("failed to read the leptos configuration").leptos_options;
    let address = options.site_addr;
    let listener = TcpListener::bind(address).await.expect("failed to bind the listen address");
    tracing::info!("listening on {address}");
    serve(listener, options, Services::from_env(pool)).await;
}

/// Serves until told to stop, then finishes the current requests. Queued emails stay in the database.
async fn serve(listener: TcpListener, options: LeptosOptions, services: Services) {
    if is_local_env() {
        observe::spawn(outbox::poll(services.clone()));
        observe::spawn(requests::poll(services.clone()));
    }
    let (signal, mut signalled) = watch::channel(false);
    observe::spawn(async move {
        stop_requested().await;
        tracing::info!("stopping");
        signal.send_replace(true);
    });

    let mut stop = signalled.clone();
    let server = axum::serve(listener, router::build_router(options, services)).with_graceful_shutdown(async move {
        let _ = stop.wait_for(|stop| *stop).await;
    });
    let deadline = async {
        let _ = signalled.wait_for(|stop| *stop).await;
        tokio::time::sleep(SHUTDOWN_TIMEOUT).await;
    };
    tokio::select! {
        result = server => {
            result.expect("server error");
            tracing::info!("stopped");
        }
        _ = deadline => tracing::warn!(action = "server.stop", "stopped before all requests finished"),
    }
}

/// Cloud Run sends SIGTERM. Ctrl-C is for development.
async fn stop_requested() {
    let mut terminate = signal(SignalKind::terminate()).expect("failed to listen for SIGTERM");
    tokio::select! {
        _ = terminate.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}
