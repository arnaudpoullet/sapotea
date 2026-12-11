mod test_utils;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::{Json, Router, routing::get};
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use common::model::enums::Locale;
use common::routes::ABS_SEND_EMAILS;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use rsa::PrivateKey;
use rsa::pkcs1::EncodeRsaPrivateKey;
use rsa::traits::PublicKeyParts;
use serde_json::{Value, json};
use server::auth::scheduler::Scheduler;
use server::auth::token::now_secs;
use server::{email, outbox};
use std::sync::Arc;
use test_utils::TestApp;

const ACCOUNT: &str = "scheduler@project.iam.gserviceaccount.com";
const AUDIENCE: &str = "http://localhost:3000";
const KEY_ID: &str = "key-1";

/// Too small for production, but quick to make.
fn new_key() -> PrivateKey {
    PrivateKey::new(&mut rand::rng(), 1024).unwrap()
}

/// Publishes the key as Google does, and returns where.
async fn publish(key: &PrivateKey) -> String {
    let number = |bytes: Vec<u8>| BASE64_URL_SAFE_NO_PAD.encode(bytes);
    let keys = json!({ "keys": [{
        "kty": "RSA", "alg": "RS256", "use": "sig", "kid": KEY_ID,
        "n": number(key.n_bytes().to_vec()), "e": number(key.e_bytes().to_vec()),
    }] });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/certs", listener.local_addr().unwrap());
    let router = Router::new().route("/certs", get(|| async move { Json(keys) }));
    tokio::spawn(async move { axum::serve(listener, router).await });
    url
}

fn sign(key: &PrivateKey, claims: &Value) -> String {
    let header = Header {
        kid: Some(KEY_ID.into()),
        ..Header::new(Algorithm::RS256)
    };
    let key = EncodingKey::from_rsa_der(key.to_pkcs1_der().unwrap().as_bytes());
    encode(&header, claims, &key).unwrap()
}

fn claims() -> Value {
    json!({ "iss": "https://accounts.google.com", "aud": AUDIENCE, "exp": now_secs() + 600, "email": ACCOUNT, "email_verified": true })
}

async fn call(app: &TestApp, token: Option<&str>) -> StatusCode {
    let mut request = Request::post(ABS_SEND_EMAILS);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    app.send(request.body(Body::empty()).unwrap()).await.status()
}

#[tokio::test]
async fn only_our_scheduler_sends_the_emails() {
    let mut app = TestApp::new().await;
    let key = new_key();
    let valid = sign(&key, &claims());
    assert_eq!(call(&app, Some(&valid)).await, StatusCode::UNAUTHORIZED, "no scheduler is configured");
    app.services.scheduler = Some(Arc::new(Scheduler::new(&publish(&key).await, AUDIENCE, ACCOUNT)));

    let invitation = email::invitation("ada@example.com", "Org", "LINK", Locale::En);
    outbox::queue(&app.services, &invitation).await.unwrap();

    assert_eq!(call(&app, None).await, StatusCode::UNAUTHORIZED);
    assert_eq!(call(&app, Some("garbage")).await, StatusCode::UNAUTHORIZED);
    assert_eq!(call(&app, Some(&sign(&new_key(), &claims()))).await, StatusCode::UNAUTHORIZED, "signed by someone else");
    let wrong = [
        ("iss", json!("https://evil.example")),
        ("aud", json!("https://other.example")),
        ("exp", json!(now_secs() - 600)),
        ("email", json!("other@project.iam.gserviceaccount.com")),
        ("email_verified", json!(false)),
    ];
    for (claim, value) in wrong {
        let mut claims = claims();
        claims[claim] = value;
        assert_eq!(call(&app, Some(&sign(&key, &claims))).await, StatusCode::UNAUTHORIZED, "{claim}");
    }
    let waiting: i64 = sqlx::query_scalar("SELECT count(*) FROM outbox").fetch_one(&app.services.pool).await.unwrap();
    assert_eq!(waiting, 1, "a refused call must send nothing");

    assert_eq!(call(&app, Some(&valid)).await, StatusCode::NO_CONTENT);
    let waiting: i64 = sqlx::query_scalar("SELECT count(*) FROM outbox").fetch_one(&app.services.pool).await.unwrap();
    assert_eq!(waiting, 0);
}
