//! Collects payments. Only the file of a provider knows its URLs, payloads and signatures. See
//! `docs/agents/payments.md`.

pub mod manual;
pub mod stub;

use axum::http::HeaderMap;
use common::model::enums::PaymentProvider;
use common::model::payment::Checkout;
use manual::Manual;
use rust_decimal::Decimal;
use std::env;
use stub::Stub;
use uuid::Uuid;

pub enum Payments {
    Manual(Manual),
    Stub(Stub),
}

/// What a provider needs to collect a payment.
pub struct NewPayment<'a> {
    pub id: Uuid,
    /// Where the customer goes back to, on our site.
    pub return_path: &'a str,
}

/// Money that a provider says it collected.
pub struct Collected {
    pub payment_id: Uuid,
    pub amount: Decimal,
    /// Unix time in seconds.
    pub paid_at: i64,
    /// The provider's name for the transaction.
    pub reference: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum WebhookError {
    /// It does not come from the provider.
    Forged,
    /// Without the parser's message, which can quote a customer.
    Unreadable,
}

impl Payments {
    /// `None`, and nobody can pay, without a way to pay.
    pub fn from_env(is_test: bool) -> Option<Self> {
        let provider = env::var("PAYMENT_PROVIDER").ok().filter(|name| !name.is_empty());
        let provider = provider.map_or(PaymentProvider::Manual, |name| name.parse().expect("PAYMENT_PROVIDER must name a provider"));
        Self::new(provider, is_test)
    }

    fn new(provider: PaymentProvider, is_test: bool) -> Option<Self> {
        match provider {
            PaymentProvider::Manual => Manual::from_env().map(Self::Manual),
            PaymentProvider::Stub => {
                assert!(is_test, "the stub gives goods away: it only runs with ENV=local or ENV=staging");
                Some(Self::Stub(Stub))
            }
        }
    }

    /// Stored with each payment, which stays with its provider after a switch.
    pub fn provider(&self) -> PaymentProvider {
        match self {
            Self::Manual(_) => PaymentProvider::Manual,
            Self::Stub(_) => PaymentProvider::Stub,
        }
    }

    /// Repeating it for the same payment is harmless. Called without any lock, because a provider can be slow.
    pub fn checkout(&self, payment: &NewPayment<'_>) -> Checkout {
        match self {
            Self::Manual(manual) => manual.checkout(),
            Self::Stub(stub) => stub.checkout(payment),
        }
    }

    pub fn read_webhook(&self, headers: &HeaderMap, body: &[u8]) -> Result<Vec<Collected>, WebhookError> {
        match self {
            // Nobody calls us: an admin looks for the transfers.
            Self::Manual(_) => Err(WebhookError::Forged),
            Self::Stub(stub) => stub.read_webhook(headers, body),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[should_panic(expected = "the stub gives goods away")]
    fn the_stub_never_runs_in_production() {
        Payments::new(PaymentProvider::Stub, false);
    }
}
