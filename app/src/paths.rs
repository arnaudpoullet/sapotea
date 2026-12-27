//! Translated page URLs. Every page is declared here once per language.

use crate::i18n::Locale;
use common::routes::{QUERY_NEXT, is_local_path, page_request};
use const_format::concatcp;
use uuid::Uuid;

pub use common::routes::{
    SEGMENT_ACCOUNT_EN as ACCOUNT_EN, SEGMENT_ACCOUNT_FR as ACCOUNT_FR, SEGMENT_EN as EN, SEGMENT_FORGOT_EN as FORGOT_EN, SEGMENT_FORGOT_FR as FORGOT_FR, SEGMENT_FR as FR,
    SEGMENT_REGISTER_EN as REGISTER_EN, SEGMENT_REGISTER_FR as REGISTER_FR, SEGMENT_REQUESTS_EN as REQUESTS_EN, SEGMENT_REQUESTS_FR as REQUESTS_FR,
};

pub const ABOUT_FR: &str = "a-propos";
pub const ABOUT_EN: &str = "about";
pub const LOGIN_FR: &str = "connexion";
pub const LOGIN_EN: &str = "login";
pub const CONFIRM_FR: &str = "confirmer";
pub const CONFIRM_EN: &str = "confirm";
pub const RESET_FR: &str = "nouveau-mot-de-passe";
pub const RESET_EN: &str = "reset-password";
pub const NEW_REQUEST_FR: &str = "nouvelle-demande";
pub const NEW_REQUEST_EN: &str = "new-request";

/// Marks the first login after confirming an address, which may lead to verifying the phone.
pub const QUERY_WELCOME: &str = "welcome";
/// The request that a new one starts from.
pub const QUERY_FROM: &str = "from";

impl From<common::model::enums::Locale> for Locale {
    fn from(locale: common::model::enums::Locale) -> Self {
        match locale {
            common::model::enums::Locale::Fr => Self::fr,
            common::model::enums::Locale::En => Self::en,
        }
    }
}

impl From<Locale> for common::model::enums::Locale {
    fn from(locale: Locale) -> Self {
        match locale {
            Locale::fr => Self::Fr,
            Locale::en => Self::En,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    About,
    Login,
    Register,
    Confirm,
    ForgotPassword,
    ResetPassword,
    Account,
    Requests,
    NewRequest,
}

impl Page {
    const ALL: [Self; 10] = [
        Self::Home,
        Self::About,
        Self::Login,
        Self::Register,
        Self::Confirm,
        Self::ForgotPassword,
        Self::ResetPassword,
        Self::Account,
        Self::Requests,
        Self::NewRequest,
    ];

    pub fn path(self, locale: Locale) -> &'static str {
        match (self, locale) {
            (Self::Home, Locale::fr) => concatcp!("/", FR),
            (Self::Home, Locale::en) => concatcp!("/", EN),
            (Self::About, Locale::fr) => concatcp!("/", FR, "/", ABOUT_FR),
            (Self::About, Locale::en) => concatcp!("/", EN, "/", ABOUT_EN),
            (Self::Login, Locale::fr) => concatcp!("/", FR, "/", LOGIN_FR),
            (Self::Login, Locale::en) => concatcp!("/", EN, "/", LOGIN_EN),
            (Self::Register, Locale::fr) => concatcp!("/", FR, "/", REGISTER_FR),
            (Self::Register, Locale::en) => concatcp!("/", EN, "/", REGISTER_EN),
            (Self::Confirm, Locale::fr) => concatcp!("/", FR, "/", CONFIRM_FR),
            (Self::Confirm, Locale::en) => concatcp!("/", EN, "/", CONFIRM_EN),
            (Self::ForgotPassword, Locale::fr) => concatcp!("/", FR, "/", FORGOT_FR),
            (Self::ForgotPassword, Locale::en) => concatcp!("/", EN, "/", FORGOT_EN),
            (Self::ResetPassword, Locale::fr) => concatcp!("/", FR, "/", RESET_FR),
            (Self::ResetPassword, Locale::en) => concatcp!("/", EN, "/", RESET_EN),
            (Self::Account, Locale::fr) => concatcp!("/", FR, "/", ACCOUNT_FR),
            (Self::Account, Locale::en) => concatcp!("/", EN, "/", ACCOUNT_EN),
            (Self::Requests, Locale::fr) => concatcp!("/", FR, "/", REQUESTS_FR),
            (Self::Requests, Locale::en) => concatcp!("/", EN, "/", REQUESTS_EN),
            (Self::NewRequest, Locale::fr) => concatcp!("/", FR, "/", NEW_REQUEST_FR),
            (Self::NewRequest, Locale::en) => concatcp!("/", EN, "/", NEW_REQUEST_EN),
        }
    }

    pub fn welcome_path(self, locale: Locale) -> String {
        format!("{}?{QUERY_WELCOME}=1", self.path(locale))
    }

    /// The form for a new request, filled in with an earlier one.
    pub fn new_request_from(id: Uuid, locale: Locale) -> String {
        format!("{}?{QUERY_FROM}={id}", Self::NewRequest.path(locale))
    }

    fn from_path(path: &str, locale: Locale) -> Option<Self> {
        Self::ALL.into_iter().find(|page| page.path(locale) == path.trim_end_matches('/'))
    }
}

/// The login form, which leads back to `path`.
pub fn login_from(path: &str, locale: Locale) -> String {
    format!("{}?{QUERY_NEXT}={path}", Page::Login.path(locale))
}

/// Where a login leads.
pub fn after_login(next: Option<String>, locale: Locale) -> String {
    next.filter(|next| is_local_path(next)).unwrap_or_else(|| Page::Home.path(locale).to_owned())
}

/// The page at `path` in another language, or that language's home page.
pub fn translate(path: &str, from: Locale, to: Locale) -> String {
    let request = path.strip_prefix(Page::Requests.path(from)).and_then(|rest| rest.trim_matches('/').parse().ok());
    if let Some(id) = request {
        return page_request(to.into(), id);
    }
    Page::from_path(path, from).unwrap_or(Page::Home).path(to).to_owned()
}

#[cfg(test)]
mod tests {
    use super::{after_login, login_from, translate};
    use crate::i18n::Locale;

    #[test]
    fn translates_a_page_both_ways() {
        assert_eq!(translate("/fr/a-propos", Locale::fr, Locale::en), "/en/about");
        assert_eq!(translate("/en/about/", Locale::en, Locale::fr), "/fr/a-propos");
    }

    #[test]
    fn a_request_stays_open_in_the_other_language() {
        let id = "/6f1c1a52-6d2f-4c39-9a5e-0d2f3c1b7a10";
        assert_eq!(translate(&format!("/fr/mes-demandes{id}"), Locale::fr, Locale::en), format!("/en/my-requests{id}"));
        assert_eq!(translate("/en/my-requests", Locale::en, Locale::fr), "/fr/mes-demandes");
    }

    #[test]
    fn a_login_leads_back_to_a_page_of_this_site_only() {
        assert_eq!(login_from("/en/my-requests/1", Locale::en), "/en/login?next=/en/my-requests/1");
        assert_eq!(after_login(Some("/en/my-requests/1".into()), Locale::en), "/en/my-requests/1");
        for elsewhere in [None, Some("https://evil.example"), Some("//evil.example"), Some("/\\\\evil.example")] {
            assert_eq!(after_login(elsewhere.map(Into::into), Locale::en), "/en", "{elsewhere:?}");
        }
    }

    #[test]
    fn an_unknown_page_goes_home() {
        assert_eq!(translate("/fr/inconnu", Locale::fr, Locale::en), "/en");
    }
}
