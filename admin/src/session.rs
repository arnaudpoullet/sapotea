//! The shared session gate, in English.

use common::model::auth::AuthUser;
use common::model::enums::Locale;
use common::model::error::ErrorCode;
use common::routes::PAGE_FORGOT_EN;
use leptos::prelude::*;
use ui::session::SessionTexts;
use ui::style::LINK;

const TEXTS: SessionTexts = SessionTexts {
    email: "Email address",
    password: "Password",
    login: "Log in",
    logout: "Log out",
    continue_with: "Continue with",
};

#[component]
pub fn Gate(children: ChildrenFn) -> impl IntoView {
    let error_text = |code| error_text(code).to_owned();
    let links = || view! { <a class=LINK rel="external" href=PAGE_FORGOT_EN>"Forgot your password?"</a> };
    view! {
        <ui::session::Gate<AuthUser> texts=TEXTS locale=Locale::En error_text on_login=|_| () links>
            {children()}
        </ui::session::Gate<AuthUser>>
    }
}

pub fn error_text(code: ErrorCode) -> &'static str {
    match code {
        ErrorCode::InvalidCredentials => "The email address or password is incorrect.",
        ErrorCode::EmailUnconfirmed => "Confirm your email address first.",
        ErrorCode::AccountSuspended => "This account is suspended.",
        ErrorCode::InvalidEmail => "This email address is not valid.",
        ErrorCode::InvalidPhone => "Enter a phone number with its country code, such as +221 77 123 45 67.",
        ErrorCode::InvalidValue => "Check the values.",
        ErrorCode::InvalidUrl => "This link is not valid. It must start with https://",
        ErrorCode::InvalidName => "Enter a name.",
        ErrorCode::Forbidden => "This account is not an administrator.",
        ErrorCode::NotFound => "This no longer exists. Reload the page.",
        ErrorCode::Outdated => "Someone changed this since the page loaded. Check the new version.",
        ErrorCode::ReferenceUsed => "This transaction was already entered for another payment.",
        ErrorCode::SizeUsed => "Offers already use these dimensions. Deactivate this size and add another one.",
        ErrorCode::PriceDiffers => "The shopper's price is too far from this one. The advance does not change.",
        ErrorCode::ParcelHeld => "Something still holds this parcel. Settle it first.",
        ErrorCode::SocialLoginFailed => "Signing in failed. Try again.",
        ErrorCode::SocialEmailMissing => "Your account there has no verified email address. Use another way to log in.",
        ErrorCode::TooManyRequests => "Too many attempts. Try again later.",
        _ => "Something went wrong. Try again.",
    }
}
