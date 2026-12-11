mod test_utils;

use axum::http::StatusCode;
use common::model::auth::EmailRequest;
use common::routes::{API_BASE, AUTH_BASE, PATH_FORGOT_PASSWORD};
use server::email::{Mailer, invitation};
use server::outbox;
use test_utils::{TestApp, assert_status};

const RECIPIENT: &str = "ada@example.com";

async fn rows(app: &TestApp) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM outbox").fetch_one(&app.services.pool).await.unwrap()
}

async fn queue_one(app: &TestApp) {
    let email = invitation(RECIPIENT, "Org", "LINK", common::model::enums::Locale::En);
    outbox::queue(&app.services, &email).await.unwrap();
}

#[tokio::test]
async fn a_failed_email_is_retried_later() {
    let mut app = TestApp::new().await;
    queue_one(&app).await;
    let working = std::mem::replace(&mut app.services.mailer, Mailer::Disabled);
    outbox::deliver_due(&app.services).await.unwrap();
    app.services.mailer = working;
    assert_eq!(app.email_count().await, 0, "the retry must wait");
    assert_eq!(rows(&app).await, 1);

    sqlx::query("UPDATE outbox SET next_attempt_at = now()").execute(&app.services.pool).await.unwrap();
    assert_eq!(app.next_email().await.to, RECIPIENT);
    assert_eq!(rows(&app).await, 0);
}

#[tokio::test]
async fn an_expired_email_is_not_sent() {
    let app = TestApp::new().await;
    queue_one(&app).await;
    sqlx::query("UPDATE outbox SET expires_at = now()").execute(&app.services.pool).await.unwrap();
    assert_eq!(app.email_count().await, 0);
    assert_eq!(rows(&app).await, 0);
}

#[tokio::test]
async fn an_unknown_address_does_the_same_work_but_gets_no_email() {
    let app = TestApp::new().await;
    let request = EmailRequest { email: RECIPIENT.into() };
    let response = app.post(&format!("{API_BASE}{AUTH_BASE}{PATH_FORGOT_PASSWORD}"), &request).await;
    assert_status(&response, StatusCode::ACCEPTED);
    assert_eq!(rows(&app).await, 1);
    assert_eq!(app.email_count().await, 0);
    assert_eq!(rows(&app).await, 0);
}
