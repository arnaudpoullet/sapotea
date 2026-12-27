//! Rules shared by the forms and the server.

pub const MIN_PASSWORD_CHARS: usize = 8;
/// Bounds the work of hashing.
const MAX_PASSWORD_BYTES: usize = 256;
const MAX_NAME_CHARS: usize = 100;
const MAX_TEXT_CHARS: usize = 500;
const MAX_EMAIL_BYTES: usize = 254;

pub fn is_valid_password(password: &str) -> bool {
    password.chars().count() >= MIN_PASSWORD_CHARS && password.len() <= MAX_PASSWORD_BYTES
}

/// Names appear in emails, so they must stay on one line.
pub fn is_valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().count() <= MAX_NAME_CHARS && !name.chars().any(char::is_control)
}

/// For addresses and other free text, on one or more lines.
pub fn is_valid_text(text: &str) -> bool {
    text.chars().count() <= MAX_TEXT_CHARS && !text.chars().any(|c| c.is_control() && c != '\n' && c != '\r')
}

/// Rejects obvious mistakes. Only a confirmation email proves that an address works.
pub fn is_valid_email(email: &str) -> bool {
    let Some((local, domain)) = email.rsplit_once('@') else {
        return false;
    };
    email.len() <= MAX_EMAIL_BYTES
        && !local.is_empty()
        && !local.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !email.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | ',' | ';'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_ordinary_emails_only() {
        assert!(is_valid_email("ada.lovelace+test@example.co.uk"));
        for email in [
            "",
            "ada",
            "ada@",
            "@example.com",
            "ada@example",
            "ada@.com",
            "a b@example.com",
            "a@b@example.com",
            "a@example.com\nBcc: b@example.com",
        ] {
            assert!(!is_valid_email(email), "{email:?}");
        }
    }

    #[test]
    fn passwords_count_characters() {
        assert!(is_valid_password("éééééééé"));
        assert!(!is_valid_password("ééééééé"));
        assert!(!is_valid_password(&"a".repeat(257)));
    }

    #[test]
    fn names_stay_on_one_line() {
        assert!(is_valid_name("Jean-René"));
        assert!(!is_valid_name("  "));
        assert!(!is_valid_name("Ada\nhttp://example.com"));
    }
}
