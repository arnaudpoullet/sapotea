//! The shared session gate, in the user's language.

use crate::i18n::{Locale, t, td_string, use_i18n};
use common::model::auth::AuthUser;
use common::model::error::ErrorCode;
use common::model::organisation::BackofficeMe;
use common::routes::{PAGE_FORGOT_EN, PAGE_FORGOT_FR, PAGE_REGISTER_EN, PAGE_REGISTER_FR};
use leptos::prelude::*;
use ui::session::SessionTexts;
use ui::style::LINK;

#[component]
pub fn Gate(children: ChildrenFn) -> impl IntoView {
    let i18n = use_i18n();
    let texts = Signal::derive(move || texts(i18n.get_locale()));
    let locale = Signal::derive(move || stored_locale(i18n.get_locale()));
    let error_text = move |code| error_text(i18n.get_locale(), code);
    let on_login = move |user: AuthUser| {
        i18n.set_locale(match user.locale {
            common::model::enums::Locale::Fr => Locale::fr,
            common::model::enums::Locale::En => Locale::en,
        });
    };
    view! {
        <ui::session::Gate<BackofficeMe> texts locale error_text on_login links=Links>
            {children()}
        </ui::session::Gate<BackofficeMe>>
    }
}

#[component]
fn Links() -> impl IntoView {
    let i18n = use_i18n();
    let forgot = move || match i18n.get_locale() {
        Locale::fr => PAGE_FORGOT_FR,
        Locale::en => PAGE_FORGOT_EN,
    };
    let register = move || match i18n.get_locale() {
        Locale::fr => PAGE_REGISTER_FR,
        Locale::en => PAGE_REGISTER_EN,
    };
    view! {
        <a class=LINK rel="external" href=forgot>{t!(i18n, common.forgot)}</a>
        <a class=LINK rel="external" href=register>{t!(i18n, common.register)}</a>
    }
}

fn texts(locale: Locale) -> SessionTexts {
    SessionTexts {
        email: td_string!(locale, common.email),
        password: td_string!(locale, common.password),
        login: td_string!(locale, common.login),
        logout: td_string!(locale, common.logout),
        continue_with: td_string!(locale, common.continue_with),
    }
}

pub fn error_text(locale: Locale, code: ErrorCode) -> String {
    match code {
        ErrorCode::InvalidCredentials => td_string!(locale, common.invalid_credentials).to_string(),
        ErrorCode::EmailUnconfirmed => td_string!(locale, common.email_unconfirmed).to_string(),
        ErrorCode::AccountSuspended => td_string!(locale, common.account_suspended).to_string(),
        ErrorCode::InvalidEmail => td_string!(locale, common.invalid_email).to_string(),
        ErrorCode::InvalidPhone => td_string!(locale, common.invalid_phone).to_string(),
        ErrorCode::InvalidValue => td_string!(locale, common.invalid_value).to_string(),
        ErrorCode::PhoneRequired => td_string!(locale, shopper.phone_required).to_string(),
        ErrorCode::Outdated => td_string!(locale, shopper.outdated).to_string(),
        ErrorCode::ParcelHeld => td_string!(locale, transport.held).to_string(),
        ErrorCode::WrongCode => td_string!(locale, transport.wrong_code).to_string(),
        ErrorCode::CodeLocked => td_string!(locale, transport.locked).to_string(),
        ErrorCode::OfferExists => td_string!(locale, shopper.offer_exists).to_string(),
        ErrorCode::OfferTooLow => td_string!(locale, shopper.too_low).to_string(),
        ErrorCode::NoCarrier => td_string!(locale, shopper.no_carrier).to_string(),
        ErrorCode::NoPrice => td_string!(locale, parcels.no_price).to_string(),
        ErrorCode::PaymentChecking => td_string!(locale, parcels.payment_checking).to_string(),
        ErrorCode::InvalidUrl => td_string!(locale, parcels.invalid_url).to_string(),
        ErrorCode::AlreadyMember => td_string!(locale, common.already_member).to_string(),
        ErrorCode::SocialLoginFailed => td_string!(locale, common.social_login_failed).to_string(),
        ErrorCode::SocialEmailMissing => td_string!(locale, common.social_email_missing).to_string(),
        ErrorCode::TooManyRequests => td_string!(locale, common.too_many_requests).to_string(),
        _ => td_string!(locale, common.internal).to_string(),
    }
}

pub fn stored_locale(locale: Locale) -> common::model::enums::Locale {
    match locale {
        Locale::fr => common::model::enums::Locale::Fr,
        Locale::en => common::model::enums::Locale::En,
    }
}
