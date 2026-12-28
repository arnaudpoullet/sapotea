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
    /// The account has no phone number, and this needs one.
    PhoneRequired,
    /// The link does not lead to the chosen store.
    InvalidUrl,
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
    /// The shopper already has a live offer for this request.
    OfferExists,
    /// The customer has as many open requests as the settings allow.
    TooManyOpenRequests,
    /// The shopper asks for less than the items cost.
    OfferTooLow,
    /// No carrier has a price for this parcel.
    NoCarrier,
    /// No rule of the carrier fits what is in this parcel.
    NoPrice,
    /// The customer says they paid the difference, and an admin has to look for the money first.
    PaymentChecking,
    /// Offers were priced with these dimensions.
    SizeUsed,
    /// We cannot take payments now.
    PaymentUnavailable,
    /// This transaction was already entered.
    ReferenceUsed,
    /// The shopper's price is too far from the one that the admin saw.
    PriceDiffers,
    /// Someone changed it since the client loaded it.
    Outdated,
    /// A parcel with a problem, or with something left to pay, can't go on.
    ParcelHeld,
    WrongCode,
    /// Too many wrong codes. An admin sends another one.
    CodeLocked,
    SocialLoginFailed,
    /// The provider did not share an address that it has verified.
    SocialEmailMissing,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorResponse {
    pub code: ErrorCode,
}
