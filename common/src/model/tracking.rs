//! The store's parcel, on its way to the carrier.

use super::store::link_host;
use serde::{Deserialize, Serialize};

const MIN_NUMBER_LENGTH: usize = 8;
const MAX_NUMBER_LENGTH: usize = 40;
pub const MAX_CARRIER_LENGTH: usize = 60;
/// Fewer than that is a word or a year.
const MIN_DIGITS: usize = 6;

/// In a test environment, the fake provider follows the numbers that start with this.
pub const TEST_PREFIX: &str = "TEST";

/// The number to propose for an order in a test environment: "TESTAB23CD" for "FRSN-AB23CD".
pub fn test_number(reference: &str) -> String {
    let code = reference.rsplit('-').next().unwrap_or_default();
    format!("{TEST_PREFIX}{code}")
}

/// What a shopper enters, once, when the store has sent the parcel. Later, only an admin changes it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackingLink {
    pub url: String,
    /// Without it, nobody follows the parcel, but the customer still has the link.
    pub number: Option<String>,
    /// The company that delivers it to the carrier.
    pub carrier: String,
}

/// What an admin enters instead. At least one of the first two.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackingOverride {
    pub url: Option<String>,
    pub number: Option<String>,
    /// Without it, the provider's likeliest.
    pub carrier: Option<String>,
}

/// The name of a delivery company: one that the provider suggested, or any other.
pub fn clean_carrier(name: &str) -> Option<&str> {
    let name = name.trim();
    let is_valid = (1..=MAX_CARRIER_LENGTH).contains(&name.chars().count()) && !name.contains(char::is_control);
    is_valid.then_some(name)
}

/// As people type or copy it: without spaces, in capitals.
pub fn clean_number(number: &str) -> Option<String> {
    let number: String = number.split_whitespace().collect::<String>().to_ascii_uppercase();
    let is_valid = (MIN_NUMBER_LENGTH..=MAX_NUMBER_LENGTH).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_alphanumeric());
    is_valid.then_some(number)
}

/// The tracking number in a carrier's link: its longest part that looks like one.
pub fn number_in(link: &str) -> Option<String> {
    let link = link.trim();
    link_host(link)?;
    let parts = link.strip_prefix("https://")?.split(['/', '?', '&', '=', '#']).skip(1);
    let numbers = parts.filter_map(clean_number).filter(|number| number.bytes().filter(u8::is_ascii_digit).count() >= MIN_DIGITS);
    numbers.max_by_key(String::len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_number_in_a_link() {
        for (link, number) in [
            ("https://post.example/outils/suivre-vos-envois?code=6a12345678901", Some("6A12345678901")),
            ("https://parcel.example/track?tracknum=1Z999AA10123456784&loc=fr", Some("1Z999AA10123456784")),
            ("https://parcel.example/fr/parcels/250123456789012", Some("250123456789012")),
            ("https://shop.example/orders/status", None),
            ("not a link", None),
        ] {
            assert_eq!(number_in(link).as_deref(), number, "{link}");
        }
        assert_eq!(clean_number(" 1z99 9aa1 ").as_deref(), Some("1Z999AA1"));
        assert_eq!(clean_number("12345678,9"), None);
        for refused in ["http://shop.example/12345678", "javascript:alert(12345678)", "https://me:pw@shop.example/12345678"] {
            assert_eq!(number_in(refused), None, "{refused}");
        }
    }
}
