//! TrackingMore's API, version 4. https://www.trackingmore.com/docs/trackingmore/reference.html
//!
//! Following a number costs one credit for each courier, and again after `stop`.

use super::{Found, TrackingError, WebhookError};
use axum::http::HeaderMap;
use common::model::enums::InboundStatus;
use common::model::store::{belongs_to, link_host};
use hmac::{Hmac, KeyInit, Mac};
use reqwest::{Client, RequestBuilder};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::env;
use std::time::Duration;

const API_URL: &str = "https://api.trackingmore.com/v4";
const TIMEOUT: Duration = Duration::from_secs(10);
/// A captured signature works no longer than that.
const MAX_AGE_SECS: i64 = 5 * 60;

const SUCCESS: i32 = 200;
const EXISTS: i32 = 4101;
const NO_SUCH_NUMBER: i32 = 4102;
/// The number or its courier is wrong, or the courier wants more than a number.
const NOT_TRACKABLE: [i32; 5] = [4110, 4111, 4120, 4121, 4122];

pub struct TrackingMore {
    api_url: String,
    api_key: String,
    /// Without it, webhooks are refused, and only the scheduled task brings news.
    webhook_secret: Option<String>,
    client: Client,
}

#[derive(Deserialize)]
struct Answer {
    meta: Meta,
    #[serde(default)]
    data: serde_json::Value,
}

#[derive(Deserialize)]
struct Meta {
    code: i32,
}

#[derive(Deserialize)]
struct Courier {
    courier_name: String,
    courier_code: String,
    #[serde(default)]
    courier_url: Option<String>,
}

/// Nothing about the customer.
#[derive(Serialize)]
struct NewTracking<'a> {
    tracking_number: &'a str,
    courier_code: &'a str,
}

#[derive(Deserialize)]
struct Parcel {
    id: String,
    #[serde(default)]
    courier_code: Option<String>,
    delivery_status: String,
}

#[derive(Deserialize)]
struct Event {
    data: EventParcel,
}

#[derive(Deserialize)]
struct EventParcel {
    id: String,
}

fn status(name: &str) -> InboundStatus {
    match name {
        "pending" | "notfound" | "inforeceived" => InboundStatus::Waiting,
        "transit" | "pickup" => InboundStatus::Moving,
        "delivered" => InboundStatus::Delivered,
        "undelivered" | "exception" | "expired" => InboundStatus::Problem,
        _ => {
            tracing::error!(action = "tracking.status", name, "the provider has a new status");
            InboundStatus::Waiting
        }
    }
}

impl From<Parcel> for Found {
    fn from(parcel: Parcel) -> Self {
        Self {
            status: status(&parcel.delivery_status),
            provider_id: parcel.id,
        }
    }
}

fn error(code: i32) -> TrackingError {
    if NOT_TRACKABLE.contains(&code) {
        return TrackingError::NotTrackable;
    }
    tracing::error!(action = "tracking.call", code, "the provider refused a call");
    TrackingError::Unavailable
}

fn data<T: DeserializeOwned>(answer: Answer) -> Result<T, TrackingError> {
    if answer.meta.code != SUCCESS {
        return Err(error(answer.meta.code));
    }
    // Without the parser's message, which can quote a number.
    serde_json::from_value(answer.data).map_err(|_| {
        tracing::error!(action = "tracking.read", "cannot read the provider's answer");
        TrackingError::Unavailable
    })
}

/// The one with this name, else the one whose site the link leads to. The likeliest only without a name:
/// news about someone else's parcel would be worse than none.
fn choose(couriers: Vec<Courier>, url: Option<&str>, name: Option<&str>) -> Option<Courier> {
    let host = url.and_then(link_host);
    let is_linked = |courier: &Courier| {
        let site = courier.courier_url.as_deref().and_then(link_host);
        let site = site.as_deref().map(|site| site.strip_prefix("www.").unwrap_or(site));
        site.zip(host.as_deref()).is_some_and(|(site, host)| belongs_to(host, site))
    };
    let named = couriers.iter().position(|courier| name.is_some_and(|name| courier.courier_name.to_lowercase() == name.to_lowercase()));
    let likeliest = name.is_none().then_some(0);
    let index = named.or_else(|| couriers.iter().position(is_linked)).or(likeliest)?;
    couriers.into_iter().nth(index)
}

impl TrackingMore {
    pub fn new(api_url: String, api_key: String, webhook_secret: Option<String>) -> Self {
        let client = Client::builder().timeout(TIMEOUT).build().expect("the HTTP client is valid");
        Self {
            api_url,
            api_key,
            webhook_secret,
            client,
        }
    }

    pub fn from_env() -> Option<Self> {
        let read = |name| env::var(name).ok().filter(|value| !value.is_empty());
        let Some(api_key) = read("TRACKINGMORE_API_KEY") else {
            tracing::info!(action = "tracking.configure", "TRACKINGMORE_API_KEY is not set");
            return None;
        };
        let webhook_secret = read("TRACKINGMORE_WEBHOOK_SECRET");
        if webhook_secret.is_none() {
            tracing::warn!(action = "tracking.configure", "TRACKINGMORE_WEBHOOK_SECRET is not set: news only comes with the scheduled task");
        }
        Some(Self::new(API_URL.into(), api_key, webhook_secret))
    }

    async fn call(&self, request: RequestBuilder) -> Result<Answer, TrackingError> {
        // Without the URL, which holds the numbers.
        let failed = |error: reqwest::Error| {
            tracing::error!(action = "tracking.call", error = %error.without_url(), "cannot reach the provider");
            TrackingError::Unavailable
        };
        request.header("Tracking-Api-Key", &self.api_key).send().await.map_err(failed)?.json().await.map_err(failed)
    }

    async fn couriers(&self, number: &str) -> Result<Vec<Courier>, TrackingError> {
        let request = self.client.post(format!("{}/couriers/detect", self.api_url));
        data(self.call(request.json(&serde_json::json!({ "tracking_number": number }))).await?)
    }

    async fn parcels(&self, numbers: &[String]) -> Result<Vec<Parcel>, TrackingError> {
        let request = self.client.get(format!("{}/trackings/get?tracking_numbers={}", self.api_url, numbers.join(",")));
        let answer = self.call(request).await?;
        if answer.meta.code == NO_SUCH_NUMBER { Ok(Vec::new()) } else { data(answer) }
    }

    pub async fn carriers(&self, number: &str) -> Result<Vec<String>, TrackingError> {
        Ok(self.couriers(number).await?.into_iter().map(|courier| courier.courier_name).collect())
    }

    pub async fn register(&self, number: &str, url: Option<&str>, carrier: Option<&str>) -> Result<Found, TrackingError> {
        let courier = choose(self.couriers(number).await?, url, carrier).ok_or(TrackingError::NotTrackable)?;
        let new = NewTracking {
            tracking_number: number,
            courier_code: &courier.courier_code,
        };
        let answer = self.call(self.client.post(format!("{}/trackings/create", self.api_url)).json(&new)).await?;
        if answer.meta.code != EXISTS {
            return data::<Parcel>(answer).map(Found::from);
        }
        // Two orders in one parcel, or a call whose answer was lost.
        let known = self.parcels(&[number.to_owned()]).await?;
        let known = known.into_iter().find(|parcel| parcel.courier_code.as_ref() == Some(&courier.courier_code));
        known.map(Found::from).ok_or(TrackingError::Unavailable)
    }

    pub async fn fetch(&self, numbers: &[String]) -> Result<Vec<Found>, TrackingError> {
        Ok(self.parcels(numbers).await?.into_iter().map(Found::from).collect())
    }

    pub async fn stop(&self, id: &str) -> Result<(), TrackingError> {
        let answer = self.call(self.client.delete(format!("{}/trackings/delete/{id}", self.api_url))).await?;
        if matches!(answer.meta.code, SUCCESS | NO_SUCH_NUMBER) {
            Ok(())
        } else {
            Err(error(answer.meta.code))
        }
    }

    /// The signature only covers the time, so nothing in the body can be trusted but the wish to be asked.
    pub fn read_webhook(&self, headers: &HeaderMap, body: &[u8], now: i64) -> Result<String, WebhookError> {
        let secret = self.webhook_secret.as_deref().ok_or(WebhookError::Forged)?;
        let header = |name: &str| headers.get(name).and_then(|value| value.to_str().ok()).ok_or(WebhookError::Forged);
        let (timestamp, signature) = (header("Timestamp")?, header("Signature")?);
        let signature = hex::decode(signature).map_err(|_| WebhookError::Forged)?;
        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key length");
        mac.update(timestamp.as_bytes());
        mac.verify_slice(&signature).map_err(|_| WebhookError::Forged)?;
        let sent_at: i64 = timestamp.parse().map_err(|_| WebhookError::Forged)?;
        if now.saturating_sub(sent_at).saturating_abs() > MAX_AGE_SECS {
            return Err(WebhookError::Forged);
        }
        let event: Event = serde_json::from_slice(body).map_err(|_| WebhookError::Unreadable)?;
        Ok(event.data.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::extract::State;
    use axum::http::{HeaderValue, Method, Uri};
    use std::sync::{Arc, Mutex};

    #[test]
    fn only_a_recent_signature_opens_the_webhook() {
        // The example of the documentation.
        const TIME: i64 = 1_759_329_306;
        let signed = "a9c175d9cc0ff2f14eb1bc80bf02de8ce5e9b740b58d7f146f700296f715664a";
        let provider = TrackingMore::new(String::new(), String::new(), Some("tm_demo_secret_v4".into()));
        let headers = |signature: &str| {
            HeaderMap::from_iter([("timestamp", TIME.to_string()), ("signature", signature.to_owned())].map(|(name, value)| (name.parse().unwrap(), HeaderValue::from_str(&value).unwrap())))
        };
        let body = br#"{"code":200,"message":"Success","data":{"id":"978d","tracking_number":"94001","delivery_status":"delivered"}}"#;
        assert_eq!(provider.read_webhook(&headers(signed), body, TIME + 60), Ok("978d".into()));
        assert_eq!(provider.read_webhook(&headers(signed), b"{}", TIME), Err(WebhookError::Unreadable));
        for (headers, now) in [
            (headers(signed), TIME + MAX_AGE_SECS + 1),
            (headers(&signed.replace('a', "b")), TIME),
            (headers("zz"), TIME),
            (HeaderMap::new(), TIME),
        ] {
            assert_eq!(provider.read_webhook(&headers, body, now), Err(WebhookError::Forged));
        }
        let without_secret = TrackingMore::new(String::new(), String::new(), None);
        assert_eq!(without_secret.read_webhook(&headers(signed), body, TIME), Err(WebhookError::Forged));
    }

    type Calls = Arc<Mutex<Vec<String>>>;

    /// Answers like the provider, for a number that exists already when it starts with 9.
    async fn answer(State(calls): State<Calls>, method: Method, uri: Uri, headers: HeaderMap, body: String) -> String {
        assert_eq!(headers["tracking-api-key"], "key");
        calls.lock().unwrap().push(format!("{method} {uri} {body}"));
        let text = match uri.path() {
            "/couriers/detect" if body.contains("NOBODY") => r#"{"meta":{"code":4121,"message":"Cannot detect courier."},"data":[]}"#,
            "/couriers/detect" => {
                r#"{"meta":{"code":200},"data":[
                    {"courier_name":"First","courier_code":"first","courier_url":"https://first.example/"},
                    {"courier_name":"Second","courier_code":"second","courier_url":"https://www.second.example/track"}]}"#
            }
            "/trackings/create" if body.contains("\"9") => r#"{"meta":{"code":4101},"data":null}"#,
            "/trackings/create" if body.contains("QUOTA") => r#"{"meta":{"code":4190},"data":null}"#,
            "/trackings/create" => r#"{"meta":{"code":200},"data":{"id":"new","delivery_status":"pending","updating":true}}"#,
            "/trackings/get" => {
                r#"{"meta":{"code":200},"data":[
                    {"id":"other","courier_code":"second","delivery_status":"transit"},
                    {"id":"known","courier_code":"first","delivery_status":"delivered"}]}"#
            }
            _ => r#"{"meta":{"code":200},"data":{}}"#,
        };
        text.into()
    }

    #[tokio::test]
    async fn speaks_the_providers_language() {
        let calls = Calls::default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api_url = format!("http://{}", listener.local_addr().unwrap());
        let router = Router::new().fallback(answer).with_state(calls.clone());
        crate::observe::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let provider = TrackingMore::new(api_url, "key".into(), None);
        let found = |id: &str, status| Found { provider_id: id.into(), status };

        assert_eq!(provider.carriers("12345678").await.unwrap(), ["First", "Second"]);
        assert_eq!(provider.register("12345678", None, None).await, Ok(found("new", InboundStatus::Waiting)));
        // It exists already: the one of the right courier.
        assert_eq!(provider.register("92345678", None, None).await, Ok(found("known", InboundStatus::Delivered)));
        provider.register("12345678", Some("https://m.second.example/?n=12345678"), None).await.unwrap();
        provider.register("12345678", Some("https://m.second.example/?n=12345678"), Some("first")).await.unwrap();
        // Someone chose a company that cannot be it: better nobody than another one.
        assert_eq!(provider.register("12345678", None, Some("Third")).await, Err(TrackingError::NotTrackable));
        let couriers: Vec<_> = calls.lock().unwrap().iter().filter(|call| call.contains("/create")).map(|call| call.contains("\"first\"")).collect();
        assert_eq!(couriers, [true, true, false, true]);

        assert_eq!(provider.register("NOBODY12", None, None).await, Err(TrackingError::NotTrackable));
        assert_eq!(provider.register("QUOTA123", None, None).await, Err(TrackingError::Unavailable));
        assert_eq!(provider.fetch(&["1".into(), "2".into()]).await.unwrap().len(), 2);
        assert_eq!(provider.stop("known").await, Ok(()));
        let calls = calls.lock().unwrap();
        assert!(calls[calls.len() - 2].starts_with("GET /trackings/get?tracking_numbers=1,2"), "{calls:?}");
        assert!(calls[calls.len() - 1].starts_with("DELETE /trackings/delete/known"), "{calls:?}");
        for (name, expected) in [
            ("inforeceived", InboundStatus::Waiting),
            ("pickup", InboundStatus::Moving),
            ("expired", InboundStatus::Problem),
            ("new", InboundStatus::Waiting),
        ] {
            assert_eq!(status(name), expected);
        }
    }
}
