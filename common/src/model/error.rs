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
    /// Usually written without its country code.
    InvalidPhone,
    /// A form holds a value that its rules forbid.
    InvalidValue,
    InvalidCredentials,
    EmailUnconfirmed,
    AccountSuspended,
    InvalidToken,
    TooManyRequests,
    Unauthorized,
    Forbidden,
    NotFound,
    AlreadyMember,
    /// Someone changed it since the client loaded it.
    Outdated,
    SocialLoginFailed,
    /// The provider did not share an address that it has verified.
    SocialEmailMissing,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorResponse {
    pub code: ErrorCode,
}
