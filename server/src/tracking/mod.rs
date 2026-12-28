//! Follows parcels from the shop to the carrier. Only the file of a provider knows its URLs, payloads,
//! statuses and couriers' codes. See `docs/agents/parcels.md`.

pub mod stub;
pub mod trackingmore;

use axum::http::HeaderMap;
use common::model::enums::{InboundStatus, TrackingProvider};
use common::model::tracking::TEST_PREFIX;
use std::env;
use stub::Stub;
use trackingmore::TrackingMore;

/// How many numbers `fetch` takes at once.
pub const MAX_NUMBERS: usize = 40;

/// Every provider that is configured. After a switch, parcels on their way stay with the old one.
pub struct Tracking {
    providers: Vec<Provider>,
    /// For new parcels.
    current: TrackingProvider,
}

pub enum Provider {
    TrackingMore(TrackingMore),
    Stub(Stub),
}

/// A parcel that a provider follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// What the provider calls it.
    pub provider_id: String,
    pub status: InboundStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackingError {
    /// The provider cannot follow this number: asking again is useless.
    NotTrackable,
    /// Try again later.
    Unavailable,
}

#[derive(Debug, PartialEq, Eq)]
pub enum WebhookError {
    /// It does not come from the provider.
    Forged,
    Unreadable,
}

impl Provider {
    fn name(&self) -> TrackingProvider {
        match self {
            Self::TrackingMore(_) => TrackingProvider::Trackingmore,
            Self::Stub(_) => TrackingProvider::Stub,
        }
    }
}

impl Tracking {
    /// `None` without a provider for new parcels or for old ones.
    pub fn from_env(is_test: bool) -> Option<Self> {
        let current = env::var("TRACKING_PROVIDER").ok().filter(|name| !name.is_empty());
        let current = current.map_or(TrackingProvider::Trackingmore, |name| name.parse().expect("TRACKING_PROVIDER must name a provider"));
        let mut providers: Vec<_> = TrackingMore::from_env().map(Provider::TrackingMore).into_iter().collect();
        if is_test {
            providers.push(Provider::Stub(Stub::default()));
        }
        Self::new(providers, current, is_test)
    }

    pub fn new(providers: Vec<Provider>, current: TrackingProvider, is_test: bool) -> Option<Self> {
        let has_stub = current == TrackingProvider::Stub || providers.iter().any(|provider| provider.name() == TrackingProvider::Stub);
        assert!(is_test || !has_stub, "the stub invents deliveries: it only runs with ENV=local or ENV=staging");
        (!providers.is_empty()).then_some(Self { providers, current })
    }

    /// Who follows this new number. The real provider and the fake one work side by side in a test
    /// environment, and the number decides.
    pub fn provider_for(&self, number: &str) -> TrackingProvider {
        let is_pretend = self.can_pretend() && number.starts_with(TEST_PREFIX);
        if is_pretend { TrackingProvider::Stub } else { self.current }
    }

    /// Whether the fake provider is there.
    pub fn can_pretend(&self) -> bool {
        self.provider(TrackingProvider::Stub).is_ok()
    }

    fn provider(&self, name: TrackingProvider) -> Result<&Provider, TrackingError> {
        self.providers.iter().find(|provider| provider.name() == name).ok_or(TrackingError::Unavailable)
    }

    /// The names of the couriers that may carry this number, the likeliest first.
    pub async fn carriers(&self, number: &str) -> Result<Vec<String>, TrackingError> {
        match self.provider(self.provider_for(number))? {
            Provider::TrackingMore(provider) => provider.carriers(number).await,
            Provider::Stub(_) => Ok(vec!["Stub Express".into(), "Stub Post".into()]),
        }
    }

    /// Starts following a number. `url` is the shopper's link, and `carrier` one of the names above: both
    /// help to find the courier. Repeating it gives the same id.
    pub async fn register(&self, number: &str, url: Option<&str>, carrier: Option<&str>) -> Result<Found, TrackingError> {
        match self.provider(self.provider_for(number))? {
            Provider::TrackingMore(provider) => provider.register(number, url, carrier).await,
            Provider::Stub(stub) => Ok(stub.register(number)),
        }
    }

    /// Where these parcels are, for those that the provider knows. At most `MAX_NUMBERS`.
    pub async fn fetch(&self, provider: TrackingProvider, numbers: &[String]) -> Result<Vec<Found>, TrackingError> {
        match self.provider(provider)? {
            Provider::TrackingMore(provider) => provider.fetch(numbers).await,
            Provider::Stub(stub) => Ok(stub.fetch(numbers)),
        }
    }

    pub async fn stop(&self, provider: TrackingProvider, provider_id: &str) -> Result<(), TrackingError> {
        match self.provider(provider)? {
            Provider::TrackingMore(provider) => provider.stop(provider_id).await,
            Provider::Stub(stub) => {
                stub.stop(provider_id);
                Ok(())
            }
        }
    }

    /// Makes the fake provider say this from now on. The others ignore it.
    pub fn pretend(&self, found: &Found) {
        if let Ok(Provider::Stub(stub)) = self.provider(TrackingProvider::Stub) {
            stub.pretend(found);
        }
    }

    /// Which parcel has news. The news itself is not returned, because a provider may not sign it: fetch it.
    pub fn read_webhook(&self, provider: TrackingProvider, headers: &HeaderMap, body: &[u8], now: i64) -> Result<String, WebhookError> {
        match self.provider(provider).map_err(|_| WebhookError::Forged)? {
            Provider::TrackingMore(provider) => provider.read_webhook(headers, body, now),
            Provider::Stub(stub) => stub.read_webhook(headers, body),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[should_panic(expected = "the stub invents deliveries")]
    fn the_stub_never_runs_in_production() {
        Tracking::new(vec![Provider::Stub(Stub::default())], TrackingProvider::Stub, false);
    }
}
