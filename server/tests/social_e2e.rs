mod test_utils;

use axum::body::Body;
use axum::extract::{Form, State};
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use common::dal::users::{self, NewUser};
use common::model::enums::{Locale, SocialProvider};
use common::model::organisation::BackofficeMe;
use common::model::phone::Phone;
use common::routes::*;
use serde_json::{Value, json};
use server::auth::social::{Endpoints, Social};
use std::collections::HashMap;
use std::sync::Arc;
use test_utils::{TestApp, assert_status, session_cookie, text};
use uuid::Uuid;

const EMAIL: &str = "ada@example.com";

/// A provider on this machine: the code "good" gives a token for `profile`.
async fn provider(profile: Value) -> String {
    async fn token(Form(form): Form<HashMap<String, String>>) -> Response {
        if form["code"] != "good" || form["client_secret"] != "secret" || !form["redirect_uri"].starts_with("http://localhost:3000/api/auth/social/") {
            return (StatusCode::BAD_REQUEST, "provider internals").into_response();
        }
        Json(json!({ "access_token": "token" })).into_response()
    }
    async fn me(State(profile): State<Value>, headers: HeaderMap) -> Response {
        if headers[header::AUTHORIZATION] != "Bearer token" {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        Json(profile).into_response()
    }
    let router = Router::new().route("/token", post(token)).route("/me", get(me)).with_state(profile);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("http://{address}")
}

async fn use_provider(app: &mut TestApp, provider_name: SocialProvider, profile: Value) {
    let url = provider(profile).await;
    let endpoints = Endpoints {
        client_id: "client".into(),
        client_secret: "secret".into(),
        authorize_url: format!("{url}/authorize"),
        token_url: format!("{url}/token"),
        profile_url: format!("{url}/me"),
        scope: "email",
    };
    app.services.social = Arc::new(Social::new(HashMap::from([(provider_name, endpoints)])));
}

async fn app_with_google(profile: Value) -> TestApp {
    let mut app = TestApp::new().await;
    use_provider(&mut app, SocialProvider::Google, profile).await;
    app
}

fn google_profile() -> Value {
    json!({ "sub": "g-1", "email": EMAIL, "email_verified": true, "given_name": "Ada", "family_name": "Lovelace" })
}

async fn get_with(app: &TestApp, path: &str, cookie: &str) -> Response {
    app.send(Request::get(path).header(header::COOKIE, cookie).body(Body::empty()).unwrap()).await
}

fn location(response: &Response) -> &str {
    response.headers()[header::LOCATION].to_str().unwrap()
}

/// Starts a login and returns the cookie and the `state` sent to the provider.
async fn start(app: &TestApp, provider: SocialProvider, next: &str) -> (String, String) {
    let response = app.get(&abs_social_start(provider, next, Locale::En), None).await;
    assert_status(&response, StatusCode::SEE_OTHER);
    let cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Lax"), "{cookie}");
    let cookie = cookie.split(';').next().unwrap().to_owned();
    let state = location(&response).split("state=").nth(1).unwrap().split('&').next().unwrap().to_owned();
    (cookie, state)
}

async fn sign_in(app: &TestApp, provider: SocialProvider, next: &str, code: &str) -> Response {
    let (cookie, state) = start(app, provider, next).await;
    let response = get_with(app, &format!("{}?code={code}&state={state}", abs_social_callback(provider)), &cookie).await;
    assert_status(&response, StatusCode::SEE_OTHER);
    response
}

async fn google(app: &TestApp) -> Response {
    sign_in(app, SocialProvider::Google, "/en", "good").await
}

fn has_session(response: &Response) -> bool {
    response.headers().get_all(header::SET_COOKIE).iter().any(|cookie| cookie.to_str().unwrap().starts_with("session="))
}

async fn me(app: &TestApp, response: &Response) -> BackofficeMe {
    let response = app.get(ABS_BACKOFFICE_ME, Some(&session_cookie(response))).await;
    serde_json::from_str(&text(response).await).unwrap()
}

async fn register(app: &TestApp, confirmed: bool) -> Uuid {
    let pool = &app.services.pool;
    let user = NewUser {
        id: Uuid::new_v4(),
        email: "ADA@example.com",
        password_hash: "hash",
        first_name: "Mallory",
        last_name: "M",
        phone: &Phone::parse("+221771234567").unwrap(),
        locale: Locale::Fr,
    };
    let subject = users::register(pool, &user).await.unwrap().unwrap();
    if confirmed {
        users::confirm(pool, subject.id, subject.auth_version).await.unwrap();
    }
    subject.id
}

#[tokio::test(flavor = "multi_thread")]
async fn only_configured_providers_are_offered() {
    let app = TestApp::new().await;
    assert_eq!(text(app.get(ABS_SOCIAL_PROVIDERS, None).await).await, "[]");
    for path in [abs_social_start(SocialProvider::Google, "/en", Locale::En), "/api/auth/social/nope".into()] {
        let response = app.get(&path, None).await;
        assert_status(&response, StatusCode::NOT_FOUND);
        assert_eq!(text(response).await, r#"{"code":"not_found"}"#);
    }
    let app = app_with_google(google_profile()).await;
    assert_eq!(text(app.get(ABS_SOCIAL_PROVIDERS, None).await).await, r#"["google"]"#);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_first_login_creates_a_confirmed_account_and_later_ones_reuse_it() {
    let app = app_with_google(google_profile()).await;
    let first = google(&app).await;
    assert_eq!(location(&first), "/en");
    let user = me(&app, &first).await.user;
    assert_eq!(
        (user.email.as_str(), user.first_name.as_str(), user.last_name.as_str(), user.locale),
        (EMAIL, "Ada", "Lovelace", Locale::En)
    );
    assert_eq!(me(&app, &google(&app).await).await.user.id, user.id);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_later_login_survives_a_changed_address() {
    let mut app = app_with_google(google_profile()).await;
    let id = me(&app, &google(&app).await).await.user.id;
    use_provider(&mut app, SocialProvider::Google, json!({ "sub": "g-1", "email": "new@example.com", "email_verified": true })).await;
    let user = me(&app, &google(&app).await).await.user;
    assert_eq!((user.id, user.email.as_str()), (id, EMAIL));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_confirmed_account_is_linked_and_keeps_its_password() {
    let app = app_with_google(google_profile()).await;
    let id = register(&app, true).await;
    let user = me(&app, &google(&app).await).await.user;
    assert_eq!((user.id, user.first_name.as_str()), (id, "Mallory"));
    let account = users::find_by_email(&app.services.pool, EMAIL).await.unwrap().unwrap();
    assert_eq!((account.password_hash.as_deref(), account.auth_version), (Some("hash"), 0));
}

/// Someone may have registered another person's address, hoping they would sign in later.
#[tokio::test(flavor = "multi_thread")]
async fn an_unconfirmed_account_loses_the_password_of_whoever_registered_it() {
    let app = app_with_google(google_profile()).await;
    let id = register(&app, false).await;
    let user = me(&app, &google(&app).await).await.user;
    assert_eq!((user.id, user.first_name.as_str()), (id, "Ada"));
    let account = users::find_by_email(&app.services.pool, EMAIL).await.unwrap().unwrap();
    assert_eq!((account.password_hash, account.auth_version, account.confirmed), (None, 1, true));
    assert_eq!(account.phone, None, "the number is whoever registered the address's");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unverified_or_missing_address_is_refused() {
    let unverified = json!({ "sub": "g-1", "email": EMAIL, "email_verified": false });
    let unknown = json!({ "sub": "g-1", "email": EMAIL });
    for profile in [unverified, unknown] {
        let app = app_with_google(profile).await;
        let response = google(&app).await;
        assert_eq!(location(&response), "/en/login?login_error=social_email_missing");
        assert!(!has_session(&response));
    }
    let mut app = TestApp::new().await;
    use_provider(&mut app, SocialProvider::Facebook, json!({ "id": "f-1", "first_name": "Ada" })).await;
    let response = sign_in(&app, SocialProvider::Facebook, "/backoffice/", "good").await;
    assert_eq!(location(&response), "/backoffice/?login_error=social_email_missing");
}

#[tokio::test(flavor = "multi_thread")]
async fn facebook_works_with_a_partial_name() {
    let mut app = TestApp::new().await;
    use_provider(&mut app, SocialProvider::Facebook, json!({ "id": "f-1", "email": EMAIL })).await;
    let response = sign_in(&app, SocialProvider::Facebook, "/backoffice/", "good").await;
    assert_eq!(location(&response), "/backoffice/");
    assert_eq!(me(&app, &response).await.user.first_name, "ada");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_suspended_user_is_refused() {
    let app = app_with_google(google_profile()).await;
    google(&app).await;
    sqlx::query!("UPDATE users SET suspended_at = now()").execute(&app.services.pool).await.unwrap();
    let response = google(&app).await;
    assert_eq!(location(&response), "/en/login?login_error=account_suspended");
    assert!(!has_session(&response));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_provider_error_reveals_nothing() {
    let app = app_with_google(google_profile()).await;
    let response = sign_in(&app, SocialProvider::Google, "/en", "bad").await;
    assert_eq!(location(&response), "/en/login?login_error=social_login_failed");
    // Trying again still leads to the page they wanted.
    let response = sign_in(&app, SocialProvider::Google, "/en/my-requests/1", "bad").await;
    assert_eq!(location(&response), "/en/login?next=/en/my-requests/1&login_error=social_login_failed");
    assert!(!has_session(&response));
}

/// Otherwise an attacker could sign a victim in to the attacker's own account.
#[tokio::test(flavor = "multi_thread")]
async fn a_callback_must_belong_to_this_browsers_login() {
    let app = app_with_google(google_profile()).await;
    let (cookie, state) = start(&app, SocialProvider::Google, "/en").await;
    let callback = abs_social_callback(SocialProvider::Google);
    for (path, cookie) in [
        (format!("{callback}?code=good&state={state}"), ""),
        (format!("{callback}?code=good&state=forged"), cookie.as_str()),
        (format!("{callback}?code=good"), cookie.as_str()),
        (format!("{}?code=good&state={state}", abs_social_callback(SocialProvider::Facebook)), cookie.as_str()),
    ] {
        let response = get_with(&app, &path, cookie).await;
        assert_eq!(location(&response), "/fr/connexion?login_error=social_login_failed", "{path}");
        assert!(!has_session(&response), "{path}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn declining_returns_to_the_login_page() {
    let app = app_with_google(google_profile()).await;
    let (cookie, state) = start(&app, SocialProvider::Google, "/en").await;
    let path = format!("{}?error=access_denied&state={state}", abs_social_callback(SocialProvider::Google));
    assert_eq!(location(&get_with(&app, &path, &cookie).await), "/en/login");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_user_is_never_sent_to_another_site() {
    let app = app_with_google(google_profile()).await;
    for next in ["https://evil.example", "//evil.example", "/%5Cevil.example", "/%09/evil.example", "evil"] {
        let response = sign_in(&app, SocialProvider::Google, next, "good").await;
        assert_eq!(location(&response), "/", "{next}");
    }
}
