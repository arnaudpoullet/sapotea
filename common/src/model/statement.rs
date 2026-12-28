//! What we owe a carrier for the parcels it delivered in a month, in euros.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatementLine {
    pub reference: String,
    pub delivered_at: i64,
    /// What the customer paid for the transport, with what a heavier parcel added.
    pub gross: Decimal,
    pub commission: Decimal,
    pub net: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Statement {
    /// Such as "2026-12", in UTC.
    pub month: String,
    /// By date.
    pub lines: Vec<StatementLine>,
    pub gross: Decimal,
    pub commission: Decimal,
    pub net: Decimal,
    /// Only a month that is over can be paid.
    pub is_over: bool,
    pub paid_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarrierStatement {
    pub organisation_id: Uuid,
    pub carrier: String,
    pub statement: Statement,
}

/// An admin has sent the money.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatementPaid {
    pub month: String,
    /// What they saw on the page. It must still be right.
    pub amount: Decimal,
    pub transaction: String,
}
