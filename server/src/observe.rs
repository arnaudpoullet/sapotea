//! Request correlation: every log line of a request carries its id and matched route.
//! The raw URL is never logged, because query strings can carry tokens.

use axum::extract::{MatchedPath, Request};
use axum::http::{HeaderMap, HeaderValue};
use axum::middleware::Next;
use axum::response::Response;
use std::time::Instant;
use tracing::Instrument;
use uuid::Uuid;

const TRACE_HEADER: &str = "x-cloud-trace-context";
const REQUEST_ID_HEADER: &str = "x-request-id";
const UNMATCHED_ROUTE: &str = "unmatched";
// Cloud trace ids are 32 characters. The margin only bounds what we log.
const MAX_REQUEST_ID_LENGTH: usize = 64;

/// Cloud Run's trace id, so our logs join its own request log, else a fresh id.
fn request_id(headers: &HeaderMap) -> String {
    headers
        .get(TRACE_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split('/').next())
        .filter(|id| !id.is_empty() && id.len() <= MAX_REQUEST_ID_LENGTH && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .map(str::to_owned)
        .unwrap_or_else(|| Uuid::new_v4().simple().to_string())
}

pub async fn request_context(request: Request, next: Next) -> Response {
    let request_id = request_id(request.headers());
    let route = request.extensions().get::<MatchedPath>().map_or(UNMATCHED_ROUTE, MatchedPath::as_str);
    let span = tracing::info_span!("request", %request_id, method = %request.method(), route);
    let start = Instant::now();
    let mut response = next.run(request).instrument(span.clone()).await;
    if let Ok(value) = HeaderValue::from_str(&request_id) {
        response.headers_mut().insert(REQUEST_ID_HEADER, value);
    }
    let status = response.status().as_u16();
    let duration_ms = start.elapsed().as_millis() as u64;
    let _entered = span.enter();
    if response.status().is_server_error() {
        tracing::warn!(action = "http.request", status, duration_ms, "request failed");
    } else {
        tracing::info!(status, duration_ms, "request");
    }
    response
}

#[cfg(test)]
mod tests {
    use super::{TRACE_HEADER, request_id};
    use axum::http::{HeaderMap, HeaderValue};

    #[test]
    fn uses_the_cloud_trace_id() {
        let headers = HeaderMap::from_iter([(TRACE_HEADER.parse().unwrap(), HeaderValue::from_static("105445aa7843bc8bf206b12000100000/1;o=1"))]);
        assert_eq!(request_id(&headers), "105445aa7843bc8bf206b12000100000");
    }

    #[test]
    fn replaces_a_malformed_trace_id() {
        let headers = HeaderMap::from_iter([(TRACE_HEADER.parse().unwrap(), HeaderValue::from_static("not hex/1"))]);
        assert_eq!(request_id(&headers).len(), 32);
    }
}
