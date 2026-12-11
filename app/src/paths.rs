//! Translated page URLs. Every page is declared here once per language.

use crate::i18n::Locale;
use const_format::concatcp;

pub use common::routes::{SEGMENT_EN as EN, SEGMENT_FR as FR};

pub const ABOUT_FR: &str = "a-propos";
pub const ABOUT_EN: &str = "about";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    About,
}

impl Page {
    const ALL: [Self; 2] = [Self::Home, Self::About];

    pub fn path(self, locale: Locale) -> &'static str {
        match (self, locale) {
            (Self::Home, Locale::fr) => concatcp!("/", FR),
            (Self::Home, Locale::en) => concatcp!("/", EN),
            (Self::About, Locale::fr) => concatcp!("/", FR, "/", ABOUT_FR),
            (Self::About, Locale::en) => concatcp!("/", EN, "/", ABOUT_EN),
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
