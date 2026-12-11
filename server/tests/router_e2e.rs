mod test_utils;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use common::model::health::{HealthResponse, HealthStatus};
use common::routes::ABS_HEALTH;
use leptos::prelude::LeptosOptions;
use server::router::build_router;
use test_utils::{options, services_without_database, text};
use tower::ServiceExt;

async fn get_with_language(path: &str, language: &str) -> Response {
    let request = Request::get(path).header(header::ACCEPT_LANGUAGE, language).body(Body::empty()).unwrap();
    build_router(options(), services_without_database()).oneshot(request).await.unwrap()
}

async fn get(path: &str) -> Response {
    get_with_language(path, "fr").await
}

// Multi-threaded like production: a client-only leptos feature leaking into the
// server panics here, because `spawn_local` has no `LocalSet`.
#[tokio::test(flavor = "multi_thread")]
async fn health_answers_the_shared_type() {
    let response = get(ABS_HEALTH).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: HealthResponse = serde_json::from_str(&text(response).await).unwrap();
    assert_eq!(body.status, HealthStatus::Ok);
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_api_route_is_a_bare_404() {
    let response = get("/api/unknown").await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(text(response).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn root_redirects_to_the_visitors_language() {
    for (language, target) in [("fr-BE", "/fr"), ("en-GB", "/en"), ("de", "/fr")] {
        let response = get_with_language("/", language).await;
        assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(response.headers()[header::LOCATION], target);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn pages_use_the_language_of_their_url() {
    let cases = [
        ("/fr", "Bienvenue", "lang=\"fr\"", "/manifest.fr.webmanifest"),
        ("/fr/a-propos", "À propos", "lang=\"fr\"", "/manifest.fr.webmanifest"),
        ("/en", "Welcome", "lang=\"en\"", "/manifest.en.webmanifest"),
        ("/en/about", "About", "lang=\"en\"", "/manifest.en.webmanifest"),
    ];
    for (path, content, lang, manifest) in cases {
        // Ask for the other language: the URL must win.
        let response = get_with_language(path, if path.starts_with("/fr") { "en" } else { "fr" }).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let html = text(response).await;
        let html_tag = html.split("<html").nth(1).and_then(|rest| rest.split('>').next()).unwrap();
        assert!(html_tag.contains(lang), "{path}: {html_tag}");
        assert!(html.contains(content) && html.contains(manifest), "{path}: {html}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_page_is_a_translated_404() {
    for (path, message) in [("/fr/inconnu", "existe pas"), ("/en/unknown", "does not exist"), ("/unknown", "existe pas")] {
        let response = get(path).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        assert!(text(response).await.contains(message), "{path}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn pwa_files_are_revalidated() {
    for (path, content_type) in [("/sw.js", "javascript"), ("/manifest.fr.webmanifest", "application/manifest+json"), ("/offline.html", "text/html")] {
        let response = get(path).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-cache", "{path}");
        assert!(response.headers()[header::CONTENT_TYPE].to_str().unwrap().contains(content_type), "{path}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn spa_mounts_redirect_into_their_install_scope() {
    for mount in ["/backoffice", "/admin"] {
        let response = get(mount).await;
        assert_eq!(response.status(), StatusCode::PERMANENT_REDIRECT);
        assert_eq!(response.headers()[header::LOCATION], format!("{mount}/"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn pages_are_compressed_for_every_browser() {
    for encoding in ["zstd", "gzip"] {
        let request = Request::get("/fr").header(header::ACCEPT_ENCODING, encoding).body(Body::empty()).unwrap();
        let response = build_router(options(), services_without_database()).oneshot(request).await.unwrap();
        assert_eq!(response.headers()[header::CONTENT_ENCODING], encoding);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn precompressed_files_are_served() {
    let site_root = std::env::temp_dir().join(format!("sapotea-test-{}", uuid::Uuid::new_v4()));
    let spa = site_root.join("backoffice");
    std::fs::create_dir_all(&spa).unwrap();
    for name in ["x-1a2b3c4d5e6f7a8b.js", "x-1a2b3c4d5e6f7a8b.js.br"] {
        std::fs::write(spa.join(name), name).unwrap();
    }
    let options = LeptosOptions::builder().output_name("sapotea").site_root(site_root.to_str().unwrap()).build();
    let request = Request::get("/backoffice/x-1a2b3c4d5e6f7a8b.js").header(header::ACCEPT_ENCODING, "br").body(Body::empty()).unwrap();
    let response = build_router(options, services_without_database()).oneshot(request).await.unwrap();
    assert_eq!(response.headers()[header::CONTENT_ENCODING], "br");
    assert_eq!(response.headers()[header::CACHE_CONTROL], "public, max-age=31536000, immutable");
    std::fs::remove_dir_all(site_root).unwrap();
}

fn header(response: &Response, name: &str) -> String {
    response.headers()[name].to_str().unwrap().to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn every_response_carries_the_security_headers() {
    for path in ["/fr", "/fr/unknown", ABS_HEALTH, "/api/unknown", "/sw.js", "/backoffice", "/backoffice/"] {
        let response = get(path).await;
        assert_eq!(header(&response, "x-content-type-options"), "nosniff", "{path}");
        assert_eq!(header(&response, "referrer-policy"), "same-origin", "{path}");
        let policy = header(&response, "content-security-policy");
        assert!(policy.contains("frame-ancestors 'none'"), "{path}: {policy}");
        assert!(!policy.contains("script-src 'self' 'unsafe-inline'"), "{path}: {policy}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn inline_scripts_carry_the_nonce_of_their_page() {
    for path in ["/fr", "/fr/unknown"] {
        let response = get(path).await;
        let policy = header(&response, "content-security-policy");
        let nonce = policy.split("'nonce-").nth(1).expect(path).split('\'').next().unwrap().to_owned();
        let html = text(response).await;
        let inline = html.split("<script").skip(1).filter(|script| !script.split('>').next().unwrap().contains("src="));
        let mut count = 0;
        for script in inline {
            count += 1;
            assert!(script.split('>').next().unwrap().contains(&nonce), "{path}: {script}");
        }
        assert!(count > 0, "{path}");
    }
}
