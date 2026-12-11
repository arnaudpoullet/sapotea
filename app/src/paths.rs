//! Translated page URLs. Every page is declared here once per language.

use crate::i18n::Locale;
use const_format::concatcp;

pub use common::routes::{SEGMENT_EN as EN, SEGMENT_FORGOT_EN as FORGOT_EN, SEGMENT_FORGOT_FR as FORGOT_FR, SEGMENT_FR as FR};

pub const ABOUT_FR: &str = "a-propos";
pub const ABOUT_EN: &str = "about";
pub const LOGIN_FR: &str = "connexion";
pub const LOGIN_EN: &str = "login";
pub const REGISTER_FR: &str = "inscription";
pub const REGISTER_EN: &str = "register";
pub const CONFIRM_FR: &str = "confirmer";
pub const CONFIRM_EN: &str = "confirm";
pub const RESET_FR: &str = "nouveau-mot-de-passe";
pub const RESET_EN: &str = "reset-password";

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
}

impl Page {
    const ALL: [Self; 7] = [Self::Home, Self::About, Self::Login, Self::Register, Self::Confirm, Self::ForgotPassword, Self::ResetPassword];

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
        }
    }

    fn from_path(path: &str, locale: Locale) -> Option<Self> {
        Self::ALL.into_iter().find(|page| page.path(locale) == path.trim_end_matches('/'))
    }
}

/// The page at `path` in another language, or that language's home page.
pub fn translate(path: &str, from: Locale, to: Locale) -> &'static str {
    Page::from_path(path, from).unwrap_or(Page::Home).path(to)
}

#[cfg(test)]
mod tests {
    use super::translate;
    use crate::i18n::Locale;

    #[test]
    fn translates_a_page_both_ways() {
        assert_eq!(translate("/fr/a-propos", Locale::fr, Locale::en), "/en/about");
        assert_eq!(translate("/en/about/", Locale::en, Locale::fr), "/fr/a-propos");
    }

    #[test]
    fn an_unknown_page_goes_home() {
        assert_eq!(translate("/fr/inconnu", Locale::fr, Locale::en), "/en");
    }
}
