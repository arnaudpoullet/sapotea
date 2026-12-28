//! A parcel that a carrier receives, as each side sees it.

use super::enums::{DeliveryMode, DifferenceStatus, InboundStatus, ParcelStatus, ProblemKind, ShippingStatus, TransportMode};
use super::payment::OwnPayment;
use super::shipping::{AdminShipping, CustomerShipping};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use strum::{AsRefStr, EnumIter};
use uuid::Uuid;

const MAX_NOTE: usize = 500;

/// Whether the shopper can read it. Line breaks are fine.
pub fn is_valid_note(note: &str) -> bool {
    !note.trim().is_empty() && note.chars().count() <= MAX_NOTE && !note.contains(|letter: char| letter.is_control() && letter != '\n' && letter != '\r')
}

/// On its way from the store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inbound {
    pub url: Option<String>,
    pub number: Option<String>,
    /// The company that delivers it, unless an admin left the choice to the provider.
    pub carrier: Option<String>,
    pub status: InboundStatus,
    /// Whether a provider follows it. Otherwise the carrier says when it arrives.
    pub followed: bool,
}

/// An open problem, for everyone but the customer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    pub kind: ProblemKind,
    pub note: String,
    /// Unix time in seconds, like every other time here.
    pub opened_at: i64,
}

/// As its shopper sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopperParcel {
    pub status: ParcelStatus,
    pub inbound: Option<Inbound>,
    pub problem: Option<Problem>,
}

/// As its customer sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomerParcel {
    pub status: ParcelStatus,
    pub since: i64,
    pub tracking_url: Option<String>,
    /// What the store's carrier says, if someone asks them.
    pub inbound: Option<InboundStatus>,
    /// Without a word about what it is: we are looking into it.
    pub has_problem: bool,
    /// Once it leaves the carrier's warehouse.
    pub shipping: Option<CustomerShipping>,
}

/// What a parcel holds: announced by the shopper, or found by the carrier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contents {
    pub goods_type_id: Uuid,
    pub package_size_id: Uuid,
    pub weight_g: i32,
}

/// What a member of a carrier looks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum ParcelView {
    /// Not received yet, without a problem.
    Expected,
    Received,
    /// With an open problem, received or not.
    Problem,
    /// The customer still has to pay for a heavier parcel.
    ToPay,
}

/// What a heavier parcel adds to the price.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Difference {
    pub status: DifferenceStatus,
    pub euros: Decimal,
    /// In the customer's currency.
    pub amount: Decimal,
    pub currency: String,
}

/// What the customer has to pay for a heavier parcel, or has paid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnDifference {
    pub difference: Difference,
    /// The last one that they started.
    pub payment: Option<OwnPayment>,
}

/// As the carrier sees it: what to compare it with, and not who it is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarrierParcel {
    pub id: Uuid,
    /// Written on the parcel.
    pub reference: String,
    pub status: ParcelStatus,
    pub since: i64,
    pub store: String,
    pub url: String,
    pub product: String,
    pub variant: String,
    pub quantity: i32,
    pub city: String,
    pub delivery_mode: DeliveryMode,
    pub mode: TransportMode,
    pub announced: Contents,
    pub checked: Option<Contents>,
    /// Where it is.
    pub site_id: Option<Uuid>,
    /// Where it may be received: the store's country.
    pub country: String,
    pub inbound: Option<Inbound>,
    pub problem: Option<Problem>,
    pub difference: Option<Difference>,
    /// Once it joined an expedition. It can't be checked again.
    pub shipping: Option<ShippingStatus>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParcelEvent {
    pub status: ParcelStatus,
    pub site: Option<String>,
    pub at: i64,
}

/// A problem, open or solved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PastProblem {
    pub problem: Problem,
    pub closed_at: Option<i64>,
}

/// As admins see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminParcel {
    pub status: ParcelStatus,
    pub weight_g: Option<i32>,
    /// The fake provider follows it, in a test environment.
    pub is_pretend: bool,
    pub inbound: Option<Inbound>,
    /// Oldest first, both.
    pub events: Vec<ParcelEvent>,
    pub problems: Vec<PastProblem>,
    pub difference: Option<Difference>,
    pub shipping: Option<AdminShipping>,
}

/// It is here, and not checked yet.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Arrival {
    pub site_id: Uuid,
}

/// It is fine, whatever it weighs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParcelCheck {
    pub site_id: Uuid,
    pub contents: Contents,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewProblem {
    pub kind: ProblemKind,
    pub note: String,
    /// Not for a parcel that is lost.
    pub site_id: Option<Uuid>,
}

/// An admin knows that it will not come.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Loss {
    pub note: String,
}
