use axum::http::HeaderMap;
use axum::http::header::{ACCEPT_LANGUAGE, VARY};
use axum::response::{IntoResponse, Redirect};
use common::model::enums::Locale;
use common::routes::{SEGMENT_EN, SEGMENT_FR};

/// `/` has no content of its own: send the visitor to their language.
pub async fn redirect_to_language(headers: HeaderMap) -> impl IntoResponse {
    let locale = headers.get(ACCEPT_LANGUAGE).and_then(|value| value.to_str().ok()).map(Locale::from_accept_language).unwrap_or_default();
    let segment = match locale {
        Locale::Fr => SEGMENT_FR,
        Locale::En => SEGMENT_EN,
    };
    ([(VARY, ACCEPT_LANGUAGE.as_str())], Redirect::temporary(&format!("/{segment}")))
}
