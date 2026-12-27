//! Calls to the API from the three front-ends.

use crate::model::error::{ErrorCode, ErrorResponse};
use gloo_net::http::{Request, RequestBuilder, Response};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Anything that is not a documented API error, such as a network failure.
fn unexpected(_: gloo_net::Error) -> ErrorCode {
    ErrorCode::Internal
}

async fn checked(response: Result<Response, gloo_net::Error>) -> Result<Response, ErrorCode> {
    let response = response.map_err(unexpected)?;
    if response.ok() {
        return Ok(response);
    }
    Err(response.json::<ErrorResponse>().await.map_or(ErrorCode::Internal, |error| error.code))
}

pub async fn get<T: DeserializeOwned>(path: &str) -> Result<T, ErrorCode> {
    checked(Request::get(path).send().await).await?.json().await.map_err(unexpected)
}

pub async fn post<T: DeserializeOwned>(path: &str, body: &impl Serialize) -> Result<T, ErrorCode> {
    send(Request::post(path), body).await?.json().await.map_err(unexpected)
}

/// For endpoints that answer without a body.
pub async fn post_empty(path: &str, body: &impl Serialize) -> Result<(), ErrorCode> {
    send(Request::post(path), body).await.map(|_| ())
}

/// For endpoints that answer without a body.
pub async fn put_empty(path: &str, body: &impl Serialize) -> Result<(), ErrorCode> {
    send(Request::put(path), body).await.map(|_| ())
}

pub async fn delete(path: &str) -> Result<(), ErrorCode> {
    checked(Request::delete(path).send().await).await.map(|_| ())
}

async fn send(request: RequestBuilder, body: &impl Serialize) -> Result<Response, ErrorCode> {
    checked(request.json(body).map_err(unexpected)?.send().await).await
}
