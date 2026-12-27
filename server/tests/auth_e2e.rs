mod test_utils;

use axum::http::{StatusCode, header};
use axum::response::Response;
use common::dal::users;
use common::model::auth::{ConfirmRequest, EmailRequest, LoginRequest, RegisterRequest, ResetPasswordRequest, UpdatePhoneRequest};
use common::model::enums::Locale;
use common::model::error::ErrorCode;
use common::model::organisation::BackofficeMe;
use common::routes::*;
use test_utils::{TestApp, assert_error, assert_status, put, session_cookie, text, token_in};

const EMAIL: &str = "ada@example.com";
const PHONE: &str = "+221 77 123 45 67";
const PASSWORD: &str = "correct horse";

async fn register_as(app: &TestApp, email: &str, password: &str, first_name: &str) -> Response {
    let request = RegisterRequest {
        email: email.into(),
        password: password.into(),
        first_name: first_name.into(),
        last_name: "Lovelace".into(),
        phone: PHONE.into(),
        locale: Locale::En,
    };
    app.post(ABS_REGISTER, &request).await
}

async fn register(app: &TestApp) -> Response {
    register_as(app, EMAIL, PASSWORD, "Ada").await
}

async fn confirm(app: &TestApp, token: String) -> Response {
    app.post(ABS_CONFIRM, &ConfirmRequest { token }).await
}

async fn login(app: &TestApp, email: &str, password: &str) -> Response {
    app.post(
        ABS_LOGIN,
        &LoginRequest {
            email: email.into(),
            password: password.into(),
        },
    )
    .await
}

async fn reset(app: &TestApp, token: &str, password: &str) -> Response {
    app.post(
        ABS_RESET_PASSWORD,
        &ResetPasswordRequest {
            token: token.into(),
            password: password.into(),
        },
    )
    .await
}

/// Registers, confirms and logs in.
async fn signed_in(app: &TestApp) -> String {
    assert_status(&register(app).await, StatusCode::ACCEPTED);
    let token = token_in(&app.next_email().await);
    assert_status(&confirm(app, token).await, StatusCode::NO_CONTENT);
    session_cookie(&login(app, EMAIL, PASSWORD).await)
}

#[tokio::test(flavor = "multi_thread")]
async fn registers_confirms_and_logs_in() {
    let app = TestApp::new().await;
    assert_status(&register(&app).await, StatusCode::ACCEPTED);
    let email = app.next_email().await;
    assert_eq!((&*email.kind, email.to.as_str()), ("confirmation", EMAIL));
    assert!(email.body.contains("http://localhost:3000/en/confirm?token="), "{}", email.body);

    assert_error(login(&app, EMAIL, PASSWORD).await, StatusCode::FORBIDDEN, ErrorCode::EmailUnconfirmed).await;
    assert_status(&confirm(&app, token_in(&email)).await, StatusCode::NO_CONTENT);

    let response = login(&app, "ADA@example.com ", PASSWORD).await;
    assert_status(&response, StatusCode::OK);
    let cookie = session_cookie(&response);
    let BackofficeMe { user, .. } = serde_json::from_str(&text(app.get(ABS_BACKOFFICE_ME, Some(&cookie)).await).await).unwrap();
    assert_eq!((user.first_name.as_str(), user.locale, user.admin), ("Ada", Locale::En, false));
}

#[tokio::test(flavor = "multi_thread")]
async fn registration_is_validated() {
    let app = TestApp::new().await;
    for (email, password, name, code) in [
        ("ada", PASSWORD, "Ada", ErrorCode::InvalidEmail),
        (EMAIL, "short", "Ada", ErrorCode::InvalidPassword),
        (EMAIL, PASSWORD, " ", ErrorCode::InvalidName),
    ] {
        assert_error(register_as(&app, email, password, name).await, StatusCode::UNPROCESSABLE_ENTITY, code).await;
    }
    assert_eq!(app.email_count().await, 0);
}

async fn phone(app: &TestApp, cookie: &str) -> Option<String> {
    let me: BackofficeMe = serde_json::from_str(&text(app.get(ABS_BACKOFFICE_ME, Some(cookie)).await).await).unwrap();
    me.user.phone.map(|phone| phone.as_str().to_owned())
}

async fn put_phone(app: &TestApp, cookie: &str, phone: &str) -> Response {
    put(app, ABS_PHONE, cookie, &UpdatePhoneRequest { phone: phone.into() }).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_is_required_and_belongs_to_whoever_proved_the_address() {
    let app = TestApp::new().await;
    let local = RegisterRequest {
        email: EMAIL.into(),
        password: PASSWORD.into(),
        first_name: "Ada".into(),
        last_name: "Lovelace".into(),
        phone: "77 123 45 67".into(),
        locale: Locale::En,
    };
    assert_error(app.post(ABS_REGISTER, &local).await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidPhone).await;

    let cookie = signed_in(&app).await;
    assert_eq!(phone(&app, &cookie).await.as_deref(), Some("+221771234567"));
    assert_status(&put_phone(&app, &cookie, "0033 6 12 34 56 78").await, StatusCode::NO_CONTENT);
    assert_eq!(phone(&app, &cookie).await.as_deref(), Some("+33612345678"));
    assert_error(put_phone(&app, &cookie, "0612345678").await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidPhone).await;
    assert_error(put_phone(&app, "", PHONE).await, StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized).await;

    // Mallory registers Grace's address with their own number. Grace then resets the password.
    register_as(&app, "grace@example.com", PASSWORD, "Mallory").await;
    app.next_email().await;
    app.post(ABS_FORGOT_PASSWORD, &EmailRequest { email: "grace@example.com".into() }).await;
    let token = token_in(&app.next_email().await);
    assert_status(&reset(&app, &token, "a new password").await, StatusCode::NO_CONTENT);
    let cookie = session_cookie(&login(&app, "grace@example.com", "a new password").await);
    assert_eq!(phone(&app, &cookie).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn registering_a_taken_address_only_tells_its_owner() {
    let app = TestApp::new().await;
    signed_in(&app).await;
    let response = register_as(&app, "Ada@Example.com", "another password", "Mallory").await;
    assert_status(&response, StatusCode::ACCEPTED);
    let email = app.next_email().await;
    assert_eq!(email.kind, "already_registered");
    assert!(email.body.contains("Hello Ada"), "{}", email.body);
    assert_status(&login(&app, EMAIL, PASSWORD).await, StatusCode::OK);
    assert_error(login(&app, EMAIL, "another password").await, StatusCode::UNAUTHORIZED, ErrorCode::InvalidCredentials).await;
}

/// Otherwise someone could register another person's address, and have them confirm
/// a password they never chose.
#[tokio::test(flavor = "multi_thread")]
async fn registering_again_before_confirming_revokes_the_first_link() {
    let app = TestApp::new().await;
    register_as(&app, EMAIL, "first password", "Mallory").await;
    let first = token_in(&app.next_email().await);
    register(&app).await;
    let second = token_in(&app.next_email().await);
    assert_error(confirm(&app, first).await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidToken).await;
    assert_status(&confirm(&app, second).await, StatusCode::NO_CONTENT);
    assert_status(&login(&app, EMAIL, "first password").await, StatusCode::UNAUTHORIZED);
    assert_status(&login(&app, EMAIL, PASSWORD).await, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn confirmation_can_be_resent() {
    let app = TestApp::new().await;
    register(&app).await;
    app.next_email().await;
    assert_status(&app.post(ABS_RESEND_CONFIRMATION, &EmailRequest { email: EMAIL.into() }).await, StatusCode::ACCEPTED);
    let token = token_in(&app.next_email().await);
    assert_status(&confirm(&app, token).await, StatusCode::NO_CONTENT);
}

#[tokio::test(flavor = "multi_thread")]
async fn resetting_the_password_revokes_sessions_and_the_link() {
    let app = TestApp::new().await;
    let cookie = signed_in(&app).await;
    assert_status(&app.post(ABS_FORGOT_PASSWORD, &EmailRequest { email: EMAIL.into() }).await, StatusCode::ACCEPTED);
    let token = token_in(&app.next_email().await);

    assert_status(&confirm(&app, token.clone()).await, StatusCode::UNPROCESSABLE_ENTITY);
    assert_error(reset(&app, &token, "short").await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidPassword).await;
    assert_status(&reset(&app, &token, "a new password").await, StatusCode::NO_CONTENT);

    assert_error(reset(&app, &token, "yet another one").await, StatusCode::UNPROCESSABLE_ENTITY, ErrorCode::InvalidToken).await;
    assert_status(&app.get(ABS_BACKOFFICE_ME, Some(&cookie)).await, StatusCode::UNAUTHORIZED);
    assert_status(&login(&app, EMAIL, PASSWORD).await, StatusCode::UNAUTHORIZED);
    assert_status(&login(&app, EMAIL, "a new password").await, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_address_gets_the_same_answers_and_no_email() {
    let app = TestApp::new().await;
    let request = EmailRequest { email: "nobody@example.com".into() };
    for path in [ABS_FORGOT_PASSWORD, ABS_RESEND_CONFIRMATION] {
        assert_status(&app.post(path, &request).await, StatusCode::ACCEPTED);
    }
    assert_error(login(&app, &request.email, PASSWORD).await, StatusCode::UNAUTHORIZED, ErrorCode::InvalidCredentials).await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert_eq!(app.email_count().await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn guessing_a_password_is_limited() {
    let app = TestApp::new().await;
    signed_in(&app).await;
    for _ in 0..10 {
        assert_status(&login(&app, EMAIL, "wrong password").await, StatusCode::UNAUTHORIZED);
    }
    assert_error(login(&app, "ADA@example.com", PASSWORD).await, StatusCode::TOO_MANY_REQUESTS, ErrorCode::TooManyRequests).await;
    assert_status(&login(&app, "other@example.com", PASSWORD).await, StatusCode::UNAUTHORIZED);
}

#[tokio::test(flavor = "multi_thread")]
async fn sending_email_is_limited() {
    let app = TestApp::new().await;
    let request = EmailRequest { email: EMAIL.into() };
    for _ in 0..5 {
        assert_status(&app.post(ABS_FORGOT_PASSWORD, &request).await, StatusCode::ACCEPTED);
    }
    assert_status(&app.post(ABS_FORGOT_PASSWORD, &request).await, StatusCode::TOO_MANY_REQUESTS);
    assert_status(&register(&app).await, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_admins_enter_the_admin() {
    let app = TestApp::new().await;
    assert_error(app.get(ABS_ADMIN_ME, None).await, StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized).await;
    assert!(!users::make_admin(&app.services.pool, EMAIL).await.unwrap());
    let cookie = signed_in(&app).await;
    assert_error(app.get(ABS_ADMIN_ME, Some(&cookie)).await, StatusCode::FORBIDDEN, ErrorCode::Forbidden).await;
    assert!(users::make_admin(&app.services.pool, EMAIL).await.unwrap());
    assert_status(&app.get(ABS_ADMIN_ME, Some(&cookie)).await, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn suspending_ends_sessions_and_refuses_login() {
    let app = TestApp::new().await;
    let cookie = signed_in(&app).await;
    sqlx::query!("UPDATE users SET suspended_at = now()").execute(&app.services.pool).await.unwrap();
    assert_status(&app.get(ABS_BACKOFFICE_ME, Some(&cookie)).await, StatusCode::UNAUTHORIZED);
    assert_error(login(&app, EMAIL, PASSWORD).await, StatusCode::FORBIDDEN, ErrorCode::AccountSuspended).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forged_or_missing_session_is_refused() {
    let app = TestApp::new().await;
    for cookie in [None, Some("session=forged")] {
        assert_status(&app.get(ABS_BACKOFFICE_ME, cookie).await, StatusCode::UNAUTHORIZED);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn logging_out_removes_the_cookie() {
    let app = TestApp::new().await;
    let response = app.post(ABS_LOGOUT, &()).await;
    assert_status(&response, StatusCode::NO_CONTENT);
    // Without a cookie there is nothing to remove.
    assert!(!response.headers().contains_key(header::SET_COOKIE));

    let cookie = signed_in(&app).await;
    let request = axum::http::Request::post(ABS_LOGOUT).header(header::COOKIE, cookie).body(axum::body::Body::empty()).unwrap();
    let response = app.send(request).await;
    let removal = response.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(removal.starts_with("session=;") && removal.contains("Max-Age=0") && removal.contains("Path=/"), "{removal}");
}

#[tokio::test(flavor = "multi_thread")]
async fn pages_know_the_user_and_are_not_shared() {
    let app = TestApp::new().await;
    let cookie = signed_in(&app).await;
    let response = app.get("/en", Some(&cookie)).await;
    assert_eq!(response.headers()[header::CACHE_CONTROL], "private, no-cache");
    let html = text(response).await;
    assert!(html.contains("Ada") && html.contains("Log out"), "{html}");

    let html = text(app.get("/en", None).await).await;
    assert!(!html.contains("Ada") && html.contains("Log in"), "{html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_cannot_inject_a_script() {
    let app = TestApp::new().await;
    signed_in(&app).await;
    sqlx::query!("UPDATE users SET first_name = '</script><script>alert(1)</script>'")
        .execute(&app.services.pool)
        .await
        .unwrap();
    let cookie = session_cookie(&login(&app, EMAIL, PASSWORD).await);
    let html = text(app.get("/en", Some(&cookie)).await).await;
    assert!(html.contains("alert(1)") && !html.contains("<script>alert(1)"), "{html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_database_failure_reveals_nothing() {
    let app = TestApp::new().await;
    let cookie = signed_in(&app).await;
    app.services.pool.close().await;
    for response in [login(&app, EMAIL, PASSWORD).await, register(&app).await, app.get(ABS_BACKOFFICE_ME, Some(&cookie)).await] {
        assert_status(&response, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(text(response).await, r#"{"code":"internal"}"#);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_malformed_body_reveals_nothing() {
    let app = TestApp::new().await;
    for (content_type, body) in [("application/json", "{\"email\": 1}"), ("application/json", "not json"), ("text/plain", "{}")] {
        let request = axum::http::Request::post(ABS_LOGIN).header(header::CONTENT_TYPE, content_type);
        let response = app.send(request.body(axum::body::Body::from(body)).unwrap()).await;
        assert_status(&response, StatusCode::BAD_REQUEST);
        assert_eq!(text(response).await, r#"{"code":"invalid_request"}"#);
    }
}
