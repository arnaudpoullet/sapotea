use serde::{Deserialize, Serialize};
use strum::{AsRefStr, EnumString};

/// Why the API refused a request. Clients translate it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum ErrorCode {
    /// The body is not what the endpoint expects: a bug in the client.
    InvalidRequest,
    InvalidEmail,
    InvalidName,
    InvalidPassword,
    InvalidCredentials,
    EmailUnconfirmed,
    AccountSuspended,
    InvalidToken,
    TooManyRequests,
    Unauthorized,
    Forbidden,
    NotFound,
    AlreadyMember,
    SocialLoginFailed,
    /// The provider did not share an address that it has verified.
    SocialEmailMissing,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorResponse {
    pub code: ErrorCode,
}
