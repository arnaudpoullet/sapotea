use crate::auth::middleware::{load_session, require_admin};
use crate::handlers::audit::audit_routes;
use crate::handlers::auth::auth_routes;
use crate::handlers::carriers::admin_carrier_routes;
use crate::handlers::deliveries::admin_delivery_routes;
use crate::handlers::health::health_routes;
use crate::handlers::landing::redirect_to_language;
use crate::handlers::organisations::{admin_routes, backoffice_routes};
use crate::handlers::parcels::admin_parcel_routes;
use crate::handlers::payments::{admin_payment_routes, payment_routes};
use crate::handlers::phones::admin_phone_routes;
use crate::handlers::places::{admin_place_routes, place_routes};
use crate::handlers::pricing::{admin_pricing_routes, catalogue_routes};
use crate::handlers::requests::{admin_request_routes, request_routes};
use crate::handlers::settings::settings_routes;
use crate::handlers::shoppers::admin_shopper_routes;
use crate::handlers::sites::admin_site_routes;
use crate::handlers::social::social_routes;
use crate::handlers::statements::admin_statement_routes;
use crate::handlers::stores::{admin_store_routes, store_routes};
use crate::handlers::tasks::task_routes;
use crate::handlers::testing::admin_testing_routes;
use crate::handlers::tracking::admin_tracking_routes;
use crate::handlers::webhooks::webhook_routes;
use crate::observe::request_context;
use crate::payments::Payments;
use crate::payments::stub::stub_routes;
use crate::security::{allow_page_scripts, set_headers, spa_policy};
use crate::services::Services;
use app::{App, shell};
use axum::extract::{Request, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Extension, Router};
use common::routes::{ADMIN_BASE, ADMIN_MOUNT, API_BASE, AUTH_BASE, BACKOFFICE_BASE, BACKOFFICE_MOUNT, TASKS_BASE, WEBHOOKS_BASE};
use leptos::prelude::LeptosOptions;
use leptos_axum::{LeptosRoutes, file_and_error_handler_with_context, generate_route_list};
use tower_http::compression::CompressionLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;

const CACHE_FOREVER: HeaderValue = HeaderValue::from_static("public, max-age=31536000, immutable");
const CACHE_REVALIDATE: HeaderValue = HeaderValue::from_static("no-cache");
const PKG_PREFIX: &str = "/pkg/";
// Trunk puts 16 hex digits in file names. Half of that cannot appear by accident.
const MIN_HASH_LENGTH: usize = 8;

pub fn build_router(options: LeptosOptions, services: Services) -> Router {
    let site_root = options.site_root.to_string();

    // The guard covers every admin route, whichever module it comes from.
    let admin = admin_routes()
        .merge(settings_routes())
        .merge(audit_routes())
        .merge(admin_place_routes())
        .merge(admin_site_routes())
        .merge(admin_carrier_routes())
        .merge(admin_phone_routes())
        .merge(admin_pricing_routes())
        .merge(admin_shopper_routes())
        .merge(admin_store_routes())
        .merge(admin_request_routes())
        .merge(admin_payment_routes())
        .merge(admin_tracking_routes())
        .merge(admin_testing_routes())
        .merge(admin_parcel_routes())
        .merge(admin_delivery_routes())
        .merge(admin_statement_routes())
        .layer(from_fn(require_admin));
    // Only in a test environment.
    let stub = match services.payments.as_deref() {
        Some(Payments::Stub(_)) => stub_routes(),
        _ => Router::new(),
    };
    let api = Router::new()
        .merge(stub)
        .merge(health_routes())
        .merge(place_routes())
        .merge(catalogue_routes())
        .merge(store_routes())
        .merge(request_routes())
        .merge(payment_routes())
        .nest(AUTH_BASE, auth_routes().merge(social_routes()))
        .nest(BACKOFFICE_BASE, backoffice_routes())
        .nest(ADMIN_BASE, admin)
        .nest(WEBHOOKS_BASE, webhook_routes())
        .nest(TASKS_BASE, task_routes())
        .fallback(|| async { StatusCode::NOT_FOUND });

    let dynamic = Router::new()
        .route("/", get(redirect_to_language))
        .nest(API_BASE, api)
        .leptos_routes_with_context(&options, generate_route_list(App), allow_page_scripts, {
            let options = options.clone();
            move || shell(options.clone())
        })
        .layer(Extension(services.clone()))
        .layer(from_fn_with_state(services, load_session))
        .layer(CompressionLayer::new());

    // A path that is neither a route nor a file renders the app's "not found" page.
    let not_found = Router::new()
        .fallback(file_and_error_handler_with_context::<LeptosOptions, _>(allow_page_scripts, shell))
        .with_state(options.clone());
    let files = ServeDir::new(&site_root)
        .append_index_html_on_directories(false)
        .precompressed_br()
        .precompressed_gzip()
        .fallback(not_found);

    dynamic
        .merge(spa_routes(BACKOFFICE_MOUNT, &site_root))
        .merge(spa_routes(ADMIN_MOUNT, &site_root))
        .fallback_service(files)
        .layer(from_fn_with_state(options.hash_files, set_cache_policy))
        .layer(from_fn(set_headers))
        .layer(from_fn(request_context))
        .with_state(options)
}

/// Serves the SPA built into `{site_root}{mount}`. The trailing slash matters: an installed
/// app's scope is `/backoffice/`, so `/backoffice` must redirect into it.
fn spa_routes(mount: &'static str, site_root: &str) -> Router<LeptosOptions> {
    let directory = format!("{site_root}{mount}");
    let index = ServeFile::new(format!("{directory}/index.html")).precompressed_br().precompressed_gzip();
    let files = ServeDir::new(directory).precompressed_br().precompressed_gzip().fallback(index);
    // A build may lack an SPA, and tests do: its pages are then missing too.
    let policy = spa_policy(&std::fs::read_to_string(format!("{site_root}{mount}/index.html")).unwrap_or_default());
    let spa = Router::new()
        .fallback_service(files)
        .layer(from_fn(missing_file_is_404))
        .layer(SetResponseHeaderLayer::overriding(CONTENT_SECURITY_POLICY, policy));
    let with_slash = format!("{mount}/");
    let target = with_slash.clone();
    Router::new().route(mount, get(move || async move { Redirect::permanent(&target) })).nest_service(&with_slash, spa)
}

/// Only pages fall back to the SPA's index. Answering a missing script with HTML would
/// make the browser fail on it, and could be cached under the script's name.
async fn missing_file_is_404(request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let names_another_file = !path.ends_with(".html") && path.rsplit('/').next().is_some_and(|name| name.contains('.'));
    let response = next.run(request).await;
    let is_html = response.headers().get(CONTENT_TYPE).is_some_and(|value| value.as_bytes().starts_with(b"text/html"));
    if names_another_file && is_html { StatusCode::NOT_FOUND.into_response() } else { response }
}

async fn set_cache_policy(State(hash_files): State<bool>, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let immutable = (hash_files && path.starts_with(PKG_PREFIX)) || has_trunk_hash(path);
    let mut response = next.run(request).await;
    let policy = if immutable && response.status().is_success() { CACHE_FOREVER } else { CACHE_REVALIDATE };
    response.headers_mut().entry(CACHE_CONTROL).or_insert(policy);
    response
}

/// Matches `/backoffice/backoffice-1a2b3c4d5e6f7a8b_bg.wasm`. Trunk's `snippets/` directory is
/// excluded, because it is named after the module rather than the content.
fn has_trunk_hash(path: &str) -> bool {
    let in_spa = [BACKOFFICE_MOUNT, ADMIN_MOUNT].iter().any(|mount| path.strip_prefix(mount).is_some_and(|rest| rest.starts_with('/')));
    let name = path.rsplit('/').next().unwrap_or_default();
    let hash_length = name.rsplit('-').next().unwrap_or_default().bytes().take_while(u8::is_ascii_hexdigit).count();
    in_spa && !path.contains("/snippets/") && name.contains('-') && hash_length >= MIN_HASH_LENGTH
}

#[cfg(test)]
mod tests {
    use super::has_trunk_hash;

    #[test]
    fn recognises_hashed_spa_files() {
        assert!(has_trunk_hash("/backoffice/backoffice-1a2b3c4d5e6f7a8b.js"));
        assert!(has_trunk_hash("/admin/admin-1a2b3c4d5e6f7a8b_bg.wasm"));
    }

    #[test]
    fn leaves_unhashed_files_alone() {
        for path in [
            "/backoffice/sw.js",
            "/backoffice/register-sw.js",
            "/backoffice/snippets/x-1a2b3c4d5e6f7a8b/inline0.js",
            "/fr/x-1a2b3c4d5e6f7a8b.js",
        ] {
            assert!(!has_trunk_hash(path), "{path}");
        }
    }
}
