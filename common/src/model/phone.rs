use serde::{Deserialize, Serialize};

const MIN_DIGITS: usize = 7;
const MAX_DIGITS: usize = 15;

/// A phone number in international form, such as `+221771234567`. Nothing proves that it
/// belongs to whoever typed it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(transparent))]
pub struct Phone(String);

impl Phone {
    /// Accepts the usual ways to write a number, as long as it has its country code.
    pub fn parse(input: &str) -> Option<Self> {
        let compact: String = input.replace("(0)", "").chars().filter(|c| !c.is_whitespace() && !matches!(c, '.' | '-' | '(' | ')')).collect();
        let digits = compact.strip_prefix('+').or_else(|| compact.strip_prefix("00"))?;
        let valid = (MIN_DIGITS..=MAX_DIGITS).contains(&digits.len()) && !digits.starts_with('0') && digits.bytes().all(|byte| byte.is_ascii_digit());
        valid.then(|| Self(format!("+{digits}")))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Phone {
    type Error = &'static str;

    fn try_from(input: String) -> Result<Self, Self::Error> {
        Self::parse(&input).ok_or("not an international phone number")
    }
}

#[cfg(test)]
mod tests {
    use super::Phone;

    #[test]
    fn parses_international_numbers_only() {
        for input in ["+221771234567", "+221 77 123 45 67", "00221 77.123.45.67"] {
            assert_eq!(Phone::parse(input).unwrap().as_str(), "+221771234567");
        }
        assert_eq!(Phone::parse("+33 (0)6 12 34 56 78").unwrap().as_str(), "+33612345678");
        for input in ["", "77 123 45 67", "0612345678", "+0221771234567", "+221", "+22177123456a", "+1234567890123456"] {
            assert!(Phone::parse(input).is_none(), "{input:?}");
        }
    }
}
