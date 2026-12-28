//! How handlers fail. The client gets a code, and the cause goes to the log.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRequest, FromRequestParts, Path, Query, Request};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use common::model::error::{ErrorCode, ErrorResponse};
use serde::de::DeserializeOwned;

#[derive(Debug)]
pub struct ApiError(pub ErrorCode);

impl From<ErrorCode> for ApiError {
    fn from(code: ErrorCode) -> Self {
        Self(code)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match self.0 {
            ErrorCode::InvalidRequest => StatusCode::BAD_REQUEST,
            ErrorCode::InvalidEmail
            | ErrorCode::InvalidName
            | ErrorCode::InvalidPassword
            | ErrorCode::InvalidPhone
            | ErrorCode::PhoneRequired
            | ErrorCode::NoCarrier
            | ErrorCode::NoPrice
            | ErrorCode::OfferTooLow
            | ErrorCode::PriceDiffers
            | ErrorCode::InvalidUrl
            | ErrorCode::InvalidValue
            | ErrorCode::InvalidToken => StatusCode::UNPROCESSABLE_ENTITY,
            ErrorCode::InvalidCredentials | ErrorCode::Unauthorized | ErrorCode::SocialLoginFailed | ErrorCode::SocialEmailMissing => StatusCode::UNAUTHORIZED,
            ErrorCode::EmailUnconfirmed | ErrorCode::AccountSuspended | ErrorCode::Forbidden => StatusCode::FORBIDDEN,
            ErrorCode::NotFound => StatusCode::NOT_FOUND,
            ErrorCode::AlreadyMember
            | ErrorCode::OfferExists
            | ErrorCode::TooManyOpenRequests
            | ErrorCode::ReferenceUsed
            | ErrorCode::PaymentChecking
            | ErrorCode::SizeUsed
            | ErrorCode::ParcelHeld
            | ErrorCode::WrongCode
            | ErrorCode::CodeLocked
            | ErrorCode::Outdated => StatusCode::CONFLICT,
            ErrorCode::TooManyRequests => StatusCode::TOO_MANY_REQUESTS,
            ErrorCode::PaymentUnavailable => StatusCode::SERVICE_UNAVAILABLE,
            ErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (status, Json(ErrorResponse { code: self.0 })).into_response()
    }
}

/// Reads a JSON body. Axum's own extractor would answer with the parser's message.
pub struct JsonBody<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for JsonBody<T> {
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, ApiError> {
        match Json::from_request(request, state).await {
            Ok(Json(body)) => Ok(Self(body)),
            Err(rejection) => Err(invalid_body(&rejection)),
        }
    }
}

/// Reads the ids in the URL. Axum's own extractor would answer with the parser's message.
pub struct Ids<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned + Send> FromRequestParts<S> for Ids<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        match Path::from_request_parts(parts, state).await {
            Ok(Path(ids)) => Ok(Self(ids)),
            Err(_) => Err(ErrorCode::NotFound.into()),
        }
    }
}

/// Reads the query string, without answering with the parser's message.
pub struct Params<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned + Send> FromRequestParts<S> for Params<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        match Query::from_request_parts(parts, state).await {
            Ok(Query(parameters)) => Ok(Self(parameters)),
            Err(_) => Err(ErrorCode::InvalidRequest.into()),
        }
    }
}

/// Logs only the status: the message can quote the body, which may hold a password.
fn invalid_body(rejection: &JsonRejection) -> ApiError {
    tracing::warn!(action = "http.invalid_body", status = rejection.status().as_u16(), "invalid request body");
    ErrorCode::InvalidRequest.into()
}

/// Logs an unexpected failure, the only log line for it, and returns a generic error:
/// `.map_err(|error| fail!("auth.login.find_user", error))?`
#[macro_export]
macro_rules! fail {
    ($action:literal, $error:expr $(, $($field:tt)+)?) => {{
        ::tracing::error!(action = $action, error = %$error $(, $($field)+)?, "{} failed", $action);
        $crate::error::ApiError(::common::model::error::ErrorCode::Internal)
    }};
}
