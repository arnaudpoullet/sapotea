mod test_utils;

use axum::http::StatusCode;
use common::dal::{outbox, users};
use common::model::enums::Locale;
use serde_json::{Value, json as value};
use server::notifications::{self, Notification};
use std::sync::atomic::Ordering;
use test_utils::*;
use uuid::Uuid;

/// Reports what became of a message, signed by Meta.
async fn report(app: &TestApp, id: &str, status: &str, callback: Option<&str>) {
    let status = value!({ "id": id, "status": status, "timestamp": "1", "recipient_id": "221771234567", "biz_opaque_callback_data": callback });
    let body = value!({ "entry": [{ "changes": [{ "field": "messages", "value": { "statuses": [status] } }] }] }).to_string();
    assert_eq!(deliver(app, &body, &sign(&body, "secret")).await, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_notification_uses_whatsapp_or_falls_back_to_email() {
    let (app, meta) = app_with_whatsapp(None).await;
    user(&app, "ada@example.com").await;
    let ada = users::find_by_email(&app.services.pool, "ada@example.com").await.unwrap().unwrap().id;
    let request_id = Uuid::new_v4();
    let notify = async || {
        let offer = Notification::OfferReceived {
            request_id,
            product: "Running  shoes".into(),
        };
        let mut connection = app.services.pool.acquire().await.unwrap();
        notifications::queue(&app.services, &mut connection, ada, &offer).await.unwrap();
    };
    let sent = || meta.messages.lock().unwrap().len();
    let make_due = async || {
        sqlx::query("UPDATE outbox SET next_attempt_at = now() WHERE next_attempt_at < 'infinity'")
            .execute(&app.services.pool)
            .await
            .unwrap();
    };

    // Nothing personal goes to a number that nobody verified.
    notify().await;
    let email = app.next_email().await;
    assert!(email.to == "ada@example.com" && email.subject.contains("offre"), "{email:?}");
    assert!(
        email.body.contains("Running  shoes") && email.body.contains(&format!("http://localhost:3000/fr/mes-demandes/{request_id}")),
        "{email:?}"
    );
    assert_eq!(sent(), 0);

    sqlx::query("UPDATE users SET phone_verified_at = now()").execute(&app.services.pool).await.unwrap();
    notify().await;
    assert_eq!((app.email_count().await, sent()), (0, 1));
    let message: Value = meta.messages.lock().unwrap()[0].clone();
    assert_eq!(message["to"], "+221771234567");
    // Meta refuses repeated spaces.
    let template = value!({
        "name": "offer_received",
        "language": { "code": "fr" },
        "components": [{ "type": "body", "parameters": [{ "type": "text", "text": "Running shoes" }] }],
    });
    assert_eq!((&message["type"], &message["template"]), (&value!("template"), &template));

    // Meta reports a failure, twice: one email.
    report(&app, "wamid.1", "sent", None).await;
    make_due().await;
    assert_eq!((app.email_count().await, sent()), (0, 1));
    report(&app, "wamid.1", "failed", None).await;
    report(&app, "wamid.1", "failed", None).await;
    assert_eq!((app.email_count().await, sent()), (1, 1));
    report(&app, "wamid.1", "failed", None).await;
    assert_eq!((app.email_count().await, sent()), (1, 1));

    // Once delivered, a failure means nothing.
    notify().await;
    assert_eq!((app.email_count().await, sent()), (1, 2));
    report(&app, "wamid.2", "delivered", None).await;
    report(&app, "wamid.2", "failed", None).await;
    assert_eq!((app.email_count().await, sent()), (1, 2));

    // A report that comes before we have stored the message's id is recognised too.
    notify().await;
    assert_eq!(app.email_count().await, 1);
    let ours = meta.messages.lock().unwrap()[2]["biz_opaque_callback_data"].as_str().unwrap().to_owned();
    report(&app, "unknown", "failed", Some(&ours)).await;
    assert_eq!((app.email_count().await, sent()), (2, 3));

    // Another instance does not send the email of the one that Meta just refused.
    let pool = &app.services.pool;
    notify().await;
    let claimed = outbox::claim(pool).await.unwrap().unwrap();
    outbox::refused(pool, claimed.id).await.unwrap();
    assert!(outbox::claim(pool).await.unwrap().is_none());
    outbox::delete(pool, claimed.id).await.unwrap();

    // Meta refuses at once: the email follows in the same run. In English this time.
    meta.refuses.store(true, Ordering::Relaxed);
    sqlx::query("UPDATE users SET locale = $1").bind(Locale::En).execute(&app.services.pool).await.unwrap();
    notify().await;
    assert_eq!((app.email_count().await, sent()), (3, 3));
    let email = app.next_email().await;
    assert!(email.subject.contains("offer") && email.body.contains("/en/my-requests/"), "{email:?}");
}
