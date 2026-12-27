mod test_utils;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::routing::post as post_route;
use axum::{Json, Router};
use common::model::audit::AuditAction::{PhoneChanged, PhoneReleased, PhoneVerified};
use common::model::audit::AuditEntry;
use common::model::auth::{PhoneStatus, PhoneVerification, UpdatePhoneRequest};
use common::model::error::ErrorCode;
use common::model::phone::Phone;
use common::routes::*;
use hmac::{Hmac, KeyInit, Mac};
use serde_json::{Value, json as value};
use server::whatsapp::{Settings, WhatsApp};
use sha2::Sha256;
use std::sync::{Arc, Mutex};
use test_utils::*;

type Replies = Arc<Mutex<Vec<Value>>>;

/// An app whose WhatsApp replies go to a server on this machine.
async fn app_with_whatsapp(support_email: Option<&str>) -> (TestApp, Replies) {
    async fn receive(State(replies): State<Replies>, Path(id): Path<String>, headers: HeaderMap, Json(reply): Json<Value>) -> StatusCode {
        if id != "our-id" || headers[header::AUTHORIZATION] != "Bearer token" {
            return StatusCode::UNAUTHORIZED;
        }
        replies.lock().unwrap().push(reply);
        StatusCode::OK
    }
    let replies = Replies::default();
    let router = Router::new().route("/{id}/messages", post_route(receive)).with_state(replies.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api_url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let mut app = TestApp::new().await;
    app.services.whatsapp = Some(Arc::new(WhatsApp::new(Settings {
        api_url,
        number: Phone::parse("+33100000000").unwrap(),
        phone_number_id: "our-id".into(),
        access_token: "token".into(),
        app_secret: "secret".into(),
        verify_token: "chosen".into(),
        support_email: support_email.map(Into::into),
    })));
    (app, replies)
}

fn sign(body: &str, secret: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body.as_bytes());
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

async fn deliver(app: &TestApp, body: &str, signature: &str) -> StatusCode {
    let request = Request::post(ABS_WHATSAPP_WEBHOOK).header("X-Hub-Signature-256", signature);
    app.send(request.body(Body::from(body.to_owned())).unwrap()).await.status()
}

fn message(from: Option<&str>, text: &str) -> String {
    let mut message = value!({ "from_user_id": "SN.1", "id": "wamid.1", "timestamp": "1", "type": "text", "text": { "body": text } });
    if let Some(from) = from {
        message["from"] = from.into();
    }
    value!({ "object": "whatsapp_business_account", "entry": [{ "id": "1", "changes": [{ "field": "messages", "value": { "messages": [message] } }] }] }).to_string()
}

/// Delivers a message that Meta signed.
async fn receive(app: &TestApp, from: Option<&str>, text: &str) {
    let body = message(from, text);
    assert_eq!(deliver(app, &body, &sign(&body, "secret")).await, StatusCode::OK);
}

/// The code in the message that the user is asked to send.
async fn code(app: &TestApp, cookie: &str) -> String {
    let PhoneVerification { url } = json(post(app, ABS_PHONE_VERIFICATION, cookie, &()).await).await;
    assert!(url.starts_with("https://wa.me/33100000000?text=Je%20v%C3%A9rifie%20mon%20"), "{url}");
    url[url.find("SAP-").unwrap()..].to_owned()
}

async fn status(app: &TestApp, cookie: &str) -> (String, bool) {
    let status: PhoneStatus = json(app.get(ABS_PHONE, Some(cookie)).await).await;
    assert!(status.can_verify);
    (status.phone.unwrap().as_str().to_owned(), status.verified)
}

async fn save(app: &TestApp, cookie: &str, phone: &str) {
    assert_status(&put(app, ABS_PHONE, cookie, &UpdatePhoneRequest { phone: phone.into() }).await, StatusCode::NO_CONTENT);
}

/// Takes the replies sent so far, as recipients and texts.
fn take(replies: &Replies) -> Vec<(String, String)> {
    let field = |value: &Value| value.as_str().unwrap().to_owned();
    replies.lock().unwrap().drain(..).map(|reply| (field(&reply["to"]), field(&reply["text"]["body"]))).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn sending_the_whatsapp_message_verifies_the_typed_number() {
    const ADA: &str = "+33612345678";
    let (app, replies) = app_with_whatsapp(Some("help@example.com")).await;
    let cookie = user(&app, "ada@example.com").await;
    save(&app, &cookie, ADA).await;
    let typed = (ADA.to_owned(), false);
    let expire_in = async |minutes: i32| {
        let sql = "UPDATE phone_verifications SET expires_at = now() + make_interval(mins => $1)";
        sqlx::query(sql).bind(minutes).execute(&app.services.pool).await.unwrap();
    };

    // Two open pages get the same code, until it is about to expire.
    let replaced = code(&app, &cookie).await;
    assert_eq!(code(&app, &cookie).await, replaced);
    expire_in(4).await;
    let expired = code(&app, &cookie).await;
    receive(&app, Some("33612345678"), &replaced).await;
    expire_in(0).await;
    receive(&app, Some("33612345678"), &expired).await;
    let cancelled = code(&app, &cookie).await;
    save(&app, &cookie, "+33700000000").await;
    receive(&app, Some("33700000000"), &cancelled).await;
    save(&app, &cookie, ADA).await;
    assert_eq!(status(&app, &cookie).await, typed);

    let valid = code(&app, &cookie).await;
    let body = message(Some("33612345678"), &valid);
    for signature in ["", "sha256=", "sha256=zz", &sign(&body, "wrong"), &sign("other", "secret")] {
        assert_eq!(deliver(&app, &body, signature).await, StatusCode::UNAUTHORIZED, "{signature}");
    }
    receive(&app, Some("33612345678"), "Bonjour, SAP-é SAP-").await;
    receive(&app, None, &valid).await;
    for body in ["{}", "not json", r#"{"entry":[{"changes":[{"field":"messages","value":{"statuses":[{"status":"read"}]}}]}]}"#] {
        assert_eq!(deliver(&app, body, &sign(body, "secret")).await, StatusCode::OK, "{body}");
    }
    assert_eq!(take(&replies), []);
    receive(&app, Some("221771234567"), &valid).await;
    let [(to, text)] = &take(&replies)[..] else { panic!("one reply") };
    assert!(to == "+221771234567" && text.starts_with("Ce numéro n'est pas celui"), "{text}");
    assert_eq!(status(&app, &cookie).await, typed);

    receive(&app, Some("33612345678"), &format!("Bonjour ! Code : {valid}, merci")).await;
    let verified = (ADA.to_owned(), true);
    assert_eq!(status(&app, &cookie).await, verified);
    let text = "Votre numéro est vérifié pour le compte Sapotea ada@example.com. Si ce compte n'est pas le vôtre, répondez à ce message.";
    let reply = value!({
        "messaging_product": "whatsapp",
        "recipient_type": "individual",
        "to": ADA,
        "type": "text",
        "text": { "body": text },
    });
    assert_eq!(*replies.lock().unwrap(), [reply]);

    // A code works once. Saving the same number is not a change.
    receive(&app, Some("33612345678"), &valid).await;
    assert_eq!(take(&replies).len(), 1);
    save(&app, &cookie, "+33 6 12 34 56 78").await;
    assert_eq!(status(&app, &cookie).await, verified);
    save(&app, &cookie, "+33700000000").await;
    assert_eq!(status(&app, &cookie).await, ("+33700000000".to_owned(), false));

    let admin = admin(&app).await;
    let log: Vec<AuditEntry> = json(app.get(&abs_audit(0, None), Some(&admin)).await).await;
    let logged: Vec<_> = log.iter().map(|entry| (entry.action, entry.actor.as_deref(), entry.detail.as_str())).collect();
    let by_ada = |action| (action, Some("Ada Lovelace"), "");
    assert_eq!(logged, [PhoneChanged, PhoneVerified, PhoneChanged, PhoneChanged, PhoneChanged].map(by_ada));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_verified_number_belongs_to_one_account_until_an_admin_releases_it() {
    const NUMBER: &str = "+221771234567";
    let (app, replies) = app_with_whatsapp(Some("help@example.com")).await;
    let (ada, bob, admin) = (user(&app, "ada@example.com").await, user(&app, "bob@example.com").await, admin(&app).await);
    let (free, verified) = ((NUMBER.to_owned(), false), (NUMBER.to_owned(), true));
    // Typing a number does not reserve it.
    receive(&app, Some("221771234567"), &code(&app, &ada).await).await;
    assert_eq!((status(&app, &ada).await, status(&app, &bob).await), (verified.clone(), free.clone()));
    take(&replies);

    let bobs = code(&app, &bob).await;
    receive(&app, Some("221771234567"), &bobs).await;
    let [(to, text)] = &take(&replies)[..] else { panic!("one reply") };
    assert!(to == NUMBER && text.starts_with("Ce numéro est déjà vérifié"), "{text}");
    assert!(!text.contains('@'), "{text}");
    assert_eq!((status(&app, &ada).await, status(&app, &bob).await), (verified.clone(), free.clone()));
    // Even if two messages arrive at once.
    let both = sqlx::query("UPDATE users SET phone_verified_at = now()").execute(&app.services.pool).await;
    assert!(both.unwrap_err().as_database_error().unwrap().is_unique_violation());

    let request = UpdatePhoneRequest { phone: "+221 77 123 45 67".into() };
    let release = async |cookie: &str| post(&app, ABS_ADMIN_PHONE_RELEASE, cookie, &request).await;
    assert_status(&release(&bob).await, StatusCode::FORBIDDEN);
    assert_status(&release(&admin).await, StatusCode::NO_CONTENT);
    assert_error(release(&admin).await, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
    receive(&app, Some("221771234567"), &bobs).await;
    assert_eq!((status(&app, &ada).await, status(&app, &bob).await), (free, verified));

    let log: Vec<AuditEntry> = json(app.get(&abs_audit(0, None), Some(&admin)).await).await;
    let logged: Vec<_> = log.iter().map(|entry| (entry.action, entry.subject.is_some(), entry.detail.as_str())).collect();
    assert_eq!(logged, [(PhoneVerified, false, ""), (PhoneReleased, true, ""), (PhoneVerified, false, "")]);
}

#[tokio::test(flavor = "multi_thread")]
async fn other_messages_are_emailed_to_support() {
    let (app, replies) = app_with_whatsapp(Some("help@example.com")).await;
    let deliver_message = async |message: Value| {
        let body = value!({ "entry": [{ "changes": [{ "value": { "messages": [message] } }] }] }).to_string();
        assert_eq!(deliver(&app, &body, &sign(&body, "secret")).await, StatusCode::OK);
    };
    receive(&app, Some("221771234567"), "Ce compte n'est pas\nle mien\0 !").await;
    let email = app.next_email().await;
    assert_eq!((email.to.as_str(), email.subject.as_str()), ("help@example.com", "WhatsApp message from +221771234567"));
    assert!(
        email.body.contains("Ce compte n'est pas\nle mien !") && email.body.contains("https://wa.me/221771234567"),
        "{}",
        email.body
    );
    deliver_message(value!({ "from": "221771234567", "type": "image", "image": { "id": "1" } })).await;
    assert!(app.next_email().await.body.contains("(image)"));
    receive(&app, None, "Bonjour").await;
    let hidden = app.next_email().await;
    assert!(hidden.subject.ends_with("a hidden number") && !hidden.body.contains("wa.me"), "{}", hidden.body);

    // Neither codes nor reactions need an answer.
    receive(&app, Some("221771234567"), "Code : SAP-ABCDEFGHJK").await;
    deliver_message(value!({ "from": "221771234567", "type": "reaction", "reaction": { "emoji": "👍" } })).await;
    assert_eq!(app.email_count().await, 0);

    // One sender cannot flood the mailbox, nor silence the others.
    for _ in 0..10 {
        receive(&app, Some("221771234567"), "Allô ?").await;
    }
    assert_eq!(app.email_count().await, 8);
    receive(&app, Some("33612345678"), "Bonjour").await;
    assert_eq!(app.email_count().await, 9);
    assert_eq!(take(&replies), []);

    // Without an address, nobody is asked to reply.
    let (app, replies) = app_with_whatsapp(None).await;
    receive(&app, Some("221771234567"), "Bonjour").await;
    assert_eq!(app.email_count().await, 0);
    let cookie = user(&app, "ada@example.com").await;
    receive(&app, Some("221771234567"), &code(&app, &cookie).await).await;
    let expected = "Votre numéro est vérifié pour le compte Sapotea ada@example.com.";
    assert_eq!(take(&replies), [("+221771234567".to_owned(), expected.to_owned())]);
}

#[tokio::test(flavor = "multi_thread")]
async fn whatsapp_is_optional() {
    let challenge = |token: &str| format!("{ABS_WHATSAPP_WEBHOOK}?hub.mode=subscribe&hub.verify_token={token}&hub.challenge=1158201444");
    let app = TestApp::new().await;
    let cookie = user(&app, "ada@example.com").await;
    assert!(!json::<PhoneStatus>(app.get(ABS_PHONE, Some(&cookie)).await).await.can_verify);
    assert_error(post(&app, ABS_PHONE_VERIFICATION, &cookie, &()).await, StatusCode::NOT_FOUND, ErrorCode::NotFound).await;
    assert_status(&app.get(&challenge("chosen"), None).await, StatusCode::NOT_FOUND);
    assert_eq!(deliver(&app, "{}", &sign("{}", "")).await, StatusCode::NOT_FOUND);

    let (app, _) = app_with_whatsapp(Some("help@example.com")).await;
    assert_status(&post(&app, ABS_PHONE_VERIFICATION, "", &()).await, StatusCode::UNAUTHORIZED);
    assert_status(&app.get(&challenge("wrong"), None).await, StatusCode::FORBIDDEN);
    let other_mode = challenge("chosen").replace("subscribe", "unsubscribe");
    assert_status(&app.get(&other_mode, None).await, StatusCode::FORBIDDEN);
    let response = app.get(&challenge("chosen"), None).await;
    assert_status(&response, StatusCode::OK);
    assert!(response.headers()[header::CONTENT_TYPE].to_str().unwrap().starts_with("text/plain"));
    assert_eq!(text(response).await, "1158201444");
}
