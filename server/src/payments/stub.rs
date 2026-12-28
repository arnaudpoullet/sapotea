//! Pretends to be a provider, in a test environment: a page with a button that pays, and a signed
//! webhook like a real one.

use super::{Collected, NewPayment, WebhookError};
use crate::auth::token::now_secs;
use crate::error::{ApiError, Ids, Params};
use crate::fail;
use crate::handlers::webhooks::receive_payments;
use crate::services::Services;
use axum::Router;
use axum::body::Bytes;
use axum::extract::Extension;
use axum::http::{HeaderMap, HeaderValue};
use axum::response::{Html, Redirect};
use axum::routing::get;
use common::dal::payments;
use common::model::enums::PaymentProvider;
use common::model::error::ErrorCode;
use common::model::payment::Checkout;
use common::routes::{PATH_STUB_CHECKOUT, abs_stub_checkout, is_local_path};
use hmac::{Hmac, KeyInit, Mac};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use uuid::Uuid;

pub const SIGNATURE: &str = "x-stub-signature";
/// Not a secret: the stub only runs where the data is fake.
const KEY: &[u8] = b"stub";

pub struct Stub;

#[derive(Serialize, Deserialize)]
pub struct Event {
    pub payment_id: Uuid,
    pub amount: Decimal,
    pub paid_at: i64,
    pub reference: String,
}

fn mac(body: &[u8]) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(KEY).expect("HMAC accepts any key length");
    mac.update(body);
    mac
}

pub fn sign(body: &[u8]) -> String {
    hex::encode(mac(body).finalize().into_bytes())
}

impl Stub {
    pub fn checkout(&self, payment: &NewPayment<'_>) -> Checkout {
        Checkout::Redirect(format!("{}?next={}", abs_stub_checkout(payment.id), payment.return_path))
    }

    pub fn read_webhook(&self, headers: &HeaderMap, body: &[u8]) -> Result<Vec<Collected>, WebhookError> {
        let signature = headers.get(SIGNATURE).and_then(|value| hex::decode(value.as_bytes()).ok()).ok_or(WebhookError::Forged)?;
        mac(body).verify_slice(&signature).map_err(|_| WebhookError::Forged)?;
        let event: Event = serde_json::from_slice(body).map_err(|_| WebhookError::Unreadable)?;
        Ok(vec![Collected {
            payment_id: event.payment_id,
            amount: event.amount,
            paid_at: event.paid_at,
            reference: event.reference,
        }])
    }
}

/// Only with the stub.
pub fn stub_routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route(PATH_STUB_CHECKOUT, get(page).post(pay))
}

#[derive(Deserialize)]
struct Return {
    next: String,
}

impl Return {
    fn path(self) -> Result<String, ApiError> {
        if is_local_path(&self.next) { Ok(self.next) } else { Err(ErrorCode::InvalidValue.into()) }
    }
}

async fn page(Params(back): Params<Return>) -> Result<Html<String>, ApiError> {
    let next = back.path()?;
    Ok(Html(format!(
        "<!DOCTYPE html><html lang=en><title>Stub payment</title><h1>Stub payment</h1><form method=post><button>Pay</button></form><p><a href=\"{next}\">Don't pay</a></p></html>"
    )))
}

async fn pay(Extension(services): Extension<Services>, Ids(payment_id): Ids<Uuid>, Params(back): Params<Return>) -> Result<Redirect, ApiError> {
    let next = back.path()?;
    let mut transaction = services.pool.begin().await.map_err(|error| fail!("stub.begin", error))?;
    let payment = payments::lock(&mut transaction, payment_id).await.map_err(|error| fail!("stub.find", error, %payment_id))?;
    let amount = payment.ok_or(ErrorCode::NotFound)?.total;
    transaction.rollback().await.map_err(|error| fail!("stub.release", error))?;
    let event = Event {
        payment_id,
        amount,
        paid_at: i64::try_from(now_secs()).unwrap_or(i64::MAX),
        reference: Uuid::new_v4().to_string(),
    };
    let body = serde_json::to_vec(&event).map_err(|error| fail!("stub.event", error))?;
    let mut headers = HeaderMap::new();
    headers.insert(SIGNATURE, HeaderValue::from_str(&sign(&body)).expect("hexadecimal is ASCII"));
    receive_payments(&services, PaymentProvider::Stub, &headers, &Bytes::from(body)).await?;
    Ok(Redirect::to(&next))
}
