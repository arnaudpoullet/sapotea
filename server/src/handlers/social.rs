use crate::auth::session::{self, Claims};
use crate::auth::token::now_secs;
use crate::error::{ApiError, Ids};
use crate::fail;
use crate::services::Services;
use app::paths::{Page, login_from};
use axum::extract::rejection::QueryRejection;
use axum::extract::{Extension, Query};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Json, Router};
use axum_extra::extract::cookie::{Cookie, SameSite};
use common::dal::social_logins::{self, SocialProfile};
use common::model::enums::{Locale, SocialProvider};
use common::model::error::ErrorCode;
use common::model::validation::{is_valid_email, is_valid_name};
use common::routes::*;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const COOKIE_NAME: &str = "social_login";
const LIFETIME_SECS: u64 = 10 * 60;

pub fn social_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route(PATH_SOCIAL_PROVIDERS, get(providers))
        .route(PATH_SOCIAL_START, get(start))
        .route(PATH_SOCIAL_CALLBACK, get(callback))
}

/// A login under way, kept in an encrypted cookie. The provider must send `state` back,
/// which proves that this browser started the login.
#[derive(Serialize, Deserialize)]
struct Attempt {
    provider: SocialProvider,
    state: String,
    next: String,
    locale: Locale,
    started_at: u64,
}

#[derive(Default, Deserialize)]
struct StartQuery {
    next: Option<String>,
    locale: Option<Locale>,
}

/// The provider also sends an `error` when the user declines, which needs no handling
/// beyond the missing code.
#[derive(Default, Deserialize)]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
}

async fn providers(Extension(services): Extension<Services>) -> Json<Vec<SocialProvider>> {
    Json(services.social.available())
}

fn redirect_uri(services: &Services, provider: SocialProvider) -> String {
    format!("{}{}", services.base_url, abs_social_callback(provider))
}

async fn start(Extension(services): Extension<Services>, Ids(provider): Ids<SocialProvider>, headers: HeaderMap, query: Result<Query<StartQuery>, QueryRejection>) -> Result<Response, ApiError> {
    let query = query.map(|Query(query)| query).unwrap_or_default();
    let attempt = Attempt {
        provider,
        state: Uuid::new_v4().simple().to_string(),
        next: query.next.filter(|next| is_local_path(next)).unwrap_or_else(|| "/".into()),
        locale: query.locale.unwrap_or_default(),
        started_at: now_secs(),
    };
    let url = services.social.authorize_url(provider, &redirect_uri(&services, provider), &attempt.state);
    let url = url.ok_or(ErrorCode::NotFound)?;
    let value = serde_json::to_string(&attempt).expect("an attempt is serializable");
    let cookie = Cookie::build((COOKIE_NAME, value))
        .http_only(true)
        .secure(true)
        .path("/")
        // The provider's redirect back comes from another site.
        .same_site(SameSite::Lax);
    let jar = session::jar(&headers, &services.cookie_key).add(cookie);
    Ok((jar, Redirect::to(url.as_str())).into_response())
}

async fn callback(Extension(services): Extension<Services>, Ids(provider): Ids<SocialProvider>, headers: HeaderMap, query: Result<Query<CallbackQuery>, QueryRejection>) -> Response {
    let query = query.map(|Query(query)| query).unwrap_or_default();
    let jar = session::jar(&headers, &services.cookie_key);
    let attempt = jar.get(COOKIE_NAME).and_then(|cookie| serde_json::from_str::<Attempt>(cookie.value()).ok());
    let jar = jar.remove(Cookie::build(COOKIE_NAME).path("/"));
    let attempt = attempt.filter(|attempt| {
        let fresh = now_secs().saturating_sub(attempt.started_at) < LIFETIME_SECS;
        fresh && attempt.provider == provider && query.state.as_deref() == Some(attempt.state.as_str())
    });
    let Some(attempt) = attempt else {
        let page = login_page("/", Locale::default());
        return (jar, refused(&page, ErrorCode::SocialLoginFailed)).into_response();
    };
    let Some(code) = query.code else {
        return (jar, Redirect::to(&login_page(&attempt.next, attempt.locale))).into_response();
    };
    match sign_in(&services, &attempt, &code).await {
        Ok(claims) => (session::start(jar, &claims), Redirect::to(&attempt.next)).into_response(),
        Err(ApiError(code)) => (jar, refused(&login_page(&attempt.next, attempt.locale), code)).into_response(),
    }
}

async fn sign_in(services: &Services, attempt: &Attempt, code: &str) -> Result<Claims, ApiError> {
    let provider = attempt.provider;
    let profile = services.social.profile(provider, &redirect_uri(services, provider), code).await.map_err(|error| {
        let error = error.without_url();
        tracing::warn!(action = "social.profile", provider = provider.as_ref(), %error, "the provider refused the login");
        ErrorCode::SocialLoginFailed
    })?;
    let linked = social_logins::find(&services.pool, provider, &profile.id).await.map_err(|error| fail!("social.find", error))?;
    let account = match linked {
        Some(account) => account,
        None => {
            let email = profile.verified_email(provider).filter(|email| is_valid_email(email)).ok_or(ErrorCode::SocialEmailMissing)?;
            let first_name = profile.first_name.as_deref().map(str::trim).filter(|name| is_valid_name(name));
            let last_name = profile.last_name.as_deref().map(str::trim).filter(|name| is_valid_name(name));
            let profile = SocialProfile {
                provider,
                provider_user_id: &profile.id,
                email,
                // Not every profile has both names.
                first_name: first_name.unwrap_or_else(|| email.split('@').next().unwrap_or_default()),
                last_name: last_name.unwrap_or_default(),
                locale: attempt.locale,
            };
            social_logins::link(&services.pool, &profile).await.map_err(|error| fail!("social.link", error))?
        }
    };
    if account.suspended {
        return Err(ErrorCode::AccountSuspended.into());
    }
    Ok(Claims::new(account.id, account.auth_version))
}

/// The page the user came from: a SPA shows its login form at any URL.
fn login_page(next: &str, locale: Locale) -> String {
    let in_spa = [BACKOFFICE_MOUNT, ADMIN_MOUNT].iter().any(|mount| next.strip_prefix(mount).is_some_and(|rest| rest.starts_with('/')));
    let is_home = !next.trim_matches('/').contains('/');
    match (in_spa, is_home) {
        (true, _) => next.to_owned(),
        (false, true) => Page::Login.path(locale.into()).to_owned(),
        (false, false) => login_from(next, locale.into()),
    }
}

/// The page translates the code.
fn refused(page: &str, code: ErrorCode) -> Redirect {
    let separator = if page.contains('?') { '&' } else { '?' };
    Redirect::to(&format!("{page}{separator}{QUERY_LOGIN_ERROR}={}", code.as_ref()))
}
