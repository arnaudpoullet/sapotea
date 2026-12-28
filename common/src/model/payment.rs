//! Money that comes in from customers, and money that admins send.

use super::enums::{Locale, PaymentStatus, PayoutKind, PayoutStatus};
use super::money::has_at_most;
use super::phone::Phone;
use rust_decimal::{Decimal, dec};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Far above any payment, in any currency, and far below what overflows a calculation.
const MAX_RECEIVED: Decimal = dec!(1_000_000_000);
const MAX_REFERENCE: usize = 100;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartPayment {
    pub option_id: Uuid,
    /// Of the page that the customer comes back to.
    pub locale: Locale,
}

/// Starts paying for a heavier parcel.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartDifference {
    /// Of the page that the customer comes back to.
    pub locale: Locale,
}

/// A number to send money to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferAccount {
    /// A brand, such as `Wave`: the same in every language.
    pub name: String,
    pub number: Phone,
}

/// What the customer has to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Checkout {
    /// Send the money to one of these, then tell us.
    Transfer(Vec<TransferAccount>),
    /// Pay on this page.
    Redirect(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentStarted {
    pub payment_id: Uuid,
    pub option_id: Uuid,
    pub checkout: Checkout,
    pub total: Decimal,
    pub currency: String,
}

/// "I have paid".
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Declaration {
    /// The number that the money came from.
    pub payer_phone: Phone,
}

/// Money that an admin found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    /// In the customer's currency.
    pub amount: Decimal,
    /// When the customer paid, in Unix time.
    pub paid_at: i64,
    /// The transaction's number at the provider.
    pub reference: String,
    /// A further transfer for a payment that already had its money. It goes back.
    pub another: bool,
}

impl Receipt {
    pub fn is_valid(&self, decimals: u32, now: i64) -> bool {
        is_payable(self.amount, decimals) && (0..=now).contains(&self.paid_at) && is_valid_reference(&self.reference)
    }
}

/// Whether this much can be received or sent.
pub fn is_payable(amount: Decimal, decimals: u32) -> bool {
    amount > Decimal::ZERO && amount <= MAX_RECEIVED && has_at_most(amount, decimals)
}

/// Whether it can name an order or a transaction.
pub fn is_valid_reference(reference: &str) -> bool {
    !reference.trim().is_empty() && reference.chars().count() <= MAX_REFERENCE && !reference.contains(char::is_control)
}

/// The customer's last payment, as they see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnPayment {
    pub id: Uuid,
    pub status: PaymentStatus,
    pub option_id: Uuid,
    /// Whether the refund, if there is one, has been sent.
    pub refund_sent: bool,
    /// Whether the customer can still tell us that they paid, even if the offer is gone.
    pub declarable: bool,
}

/// A payment as admins see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminPayment {
    pub id: Uuid,
    pub request_id: Uuid,
    /// The request's, which the customer writes on the transfer.
    pub reference: String,
    pub customer: String,
    pub status: PaymentStatus,
    /// For a heavier parcel, and not for the offer.
    pub is_difference: bool,
    pub total: Decimal,
    pub currency: String,
    pub payer_phone: Option<Phone>,
    /// Unix time in seconds, like every other time here.
    pub created_at: i64,
    pub declared_at: Option<i64>,
    pub received: Option<Decimal>,
    pub provider_reference: Option<String>,
}

/// Money to send, or sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Payout {
    pub id: Uuid,
    pub request_id: Uuid,
    pub reference: String,
    pub kind: PayoutKind,
    pub status: PayoutStatus,
    /// The customer, or the shopper organisation.
    pub receiver: String,
    /// The number that paid, else the one of the account.
    pub phone: Option<Phone>,
    pub amount: Decimal,
    pub currency: String,
    pub created_at: i64,
    pub sent_at: Option<i64>,
    /// The transaction's number at the provider.
    pub transaction: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PayoutSent {
    /// What the admin saw and sent.
    pub amount: Decimal,
    pub transaction: String,
}

/// An advance that a shopper did not use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recovery {
    pub request_id: Uuid,
    pub reference: String,
    pub shopper: String,
    pub euros: Decimal,
}
