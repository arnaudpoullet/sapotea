//! Response headers that limit what a browser lets our pages do.

use axum::extract::Request;
use axum::http::HeaderValue;
use axum::http::header::{CONTENT_SECURITY_POLICY, HeaderName, REFERRER_POLICY, STRICT_TRANSPORT_SECURITY, X_CONTENT_TYPE_OPTIONS};
use axum::middleware::Next;
use axum::response::Response;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use leptos::nonce::use_nonce;
use leptos::prelude::expect_context;
use leptos_axum::ResponseOptions;
use sha2::{Digest, Sha256};

const HEADERS: [(HeaderName, &str); 5] = [
    (X_CONTENT_TYPE_OPTIONS, "nosniff"),
    // Our URLs can carry tokens: never tell another site where a visitor came from.
    (REFERRER_POLICY, "same-origin"),
    (STRICT_TRANSPORT_SECURITY, "max-age=31536000"),
    (HeaderName::from_static("cross-origin-opener-policy"), "same-origin"),
    (HeaderName::from_static("permissions-policy"), "camera=(), geolocation=(self), microphone=()"),
];

/// `scripts` lists the inline scripts that may run, as CSP sources.
fn content_policy(scripts: &str) -> HeaderValue {
    // `cargo leptos watch` reloads pages through a websocket on another port.
    let reload = if std::env::var_os("LEPTOS_WATCH").is_some() { " ws:" } else { "" };
    let policy = format!(
        "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'{scripts}; style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
         connect-src 'self'{reload}; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'"
    );
    HeaderValue::from_str(&policy).expect("nonces and hashes are ASCII")
}

/// Adds every header that the response does not set itself.
pub async fn set_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    for (name, value) in HEADERS {
        headers.entry(name).or_insert(HeaderValue::from_static(value));
    }
    headers.entry(CONTENT_SECURITY_POLICY).or_insert_with(|| content_policy(""));
    response
}

/// Allows the inline scripts of the page that Leptos is rendering, which carry its nonce.
pub fn allow_page_scripts() {
    if let Some(nonce) = use_nonce() {
        expect_context::<ResponseOptions>().insert_header(CONTENT_SECURITY_POLICY, content_policy(&format!(" 'nonce-{nonce}'")));
    }
}

/// Allows the inline script that Trunk writes into an SPA's index. Its content changes with each
/// build, so it is read when the server starts.
pub fn spa_policy(index_html: &str) -> HeaderValue {
    let sources: String = inline_scripts(index_html)
        .map(|script| format!(" 'sha256-{}'", BASE64_STANDARD.encode(Sha256::digest(script))))
        .collect();
    content_policy(&sources)
}

fn inline_scripts(html: &str) -> impl Iterator<Item = &str> {
    html.split("<script").skip(1).filter_map(|rest| {
        let (attributes, rest) = rest.split_once('>')?;
        let (script, _) = rest.split_once("</script>")?;
        (!attributes.contains("src=")).then_some(script)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_inline_scripts_are_hashed() {
        let html = r#"<script src="/a.js" defer></script><script type="module">alert(1)</script>"#;
        assert_eq!(inline_scripts(html).collect::<Vec<_>>(), ["alert(1)"]);
        // Computed with: printf 'alert(1)' | openssl dgst -sha256 -binary | base64
        let policy = spa_policy(html);
        assert!(policy.to_str().unwrap().contains("'sha256-bhHHL3z2vDgxUt0W3dWQOrprscmda2Y5pLsLg4GF+pI='"), "{policy:?}");
    }
}
