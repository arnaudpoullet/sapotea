//! What an admin can pretend, in a test environment.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// What can be pretended here. Nothing in production.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Testing {
    pub payments: bool,
    /// Only for the parcels that the fake provider follows.
    pub tracking: bool,
}

/// Money that arrives now for a payment. Another amount than the right one is allowed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestPayment {
    pub amount: Decimal,
}
