use super::places::is_country_code;
use super::validation::is_valid_name;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const MAX_URL_BYTES: usize = 2000;

/// A shop that customers may order from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Store {
    pub id: Uuid,
    pub name: String,
    pub country: String,
    /// Such as `example.com`. Subdomains belong to it too.
    pub domain: String,
    pub active: bool,
}

/// Lowercase labels between dots, with nothing that a browser could read differently.
fn is_host(host: &str) -> bool {
    let is_label = |label: &str| !label.is_empty() && label.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    host.contains('.') && host.split('.').all(is_label)
}

impl Store {
    pub fn is_valid(&self) -> bool {
        is_country_code(&self.country) && is_valid_name(&self.name) && is_host(&self.domain)
    }

    /// Whether a link leads to this shop. A shopper will open it, so nothing doubtful passes.
    pub fn sells(&self, url: &str) -> bool {
        link_host(url).is_some_and(|host| belongs_to(&host, &self.domain))
    }
}

/// The host of a link that is safe to show and to open, in lowercase.
pub fn link_host(url: &str) -> Option<String> {
    let host = url.strip_prefix("https://")?.split(['/', '?', '#']).next()?.to_ascii_lowercase();
    let is_safe = is_host(&host) && url.len() <= MAX_URL_BYTES && !url.chars().any(|c| c.is_whitespace() || c.is_control());
    is_safe.then_some(host)
}

/// Whether a host is this domain, or a subdomain.
pub fn belongs_to(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain).is_some_and(|start| start.is_empty() || start.ends_with('.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_must_belong_to_the_store() {
        let store = Store {
            id: Uuid::nil(),
            name: "Shop".into(),
            country: "FR".into(),
            domain: "shop.example".into(),
            active: true,
        };
        assert!(store.is_valid());
        for url in ["https://www.shop.example/fr/shoes?size=42#photo", "https://shop.example", "https://SHOP.example?x"] {
            assert!(store.sells(url), "{url}");
        }
        for url in [
            "http://shop.example",
            "https://shop.example.evil.example",
            "https://notshop.example",
            "https://shop.example@evil.example",
            "https://evil.example\\.shop.example",
            "https://evil.example/shop.example",
            "https://.shop.example",
            "https://shop.example/a b",
            "javascript:alert(1)//https://shop.example",
        ] {
            assert!(!store.sells(url), "{url}");
        }
    }
}
