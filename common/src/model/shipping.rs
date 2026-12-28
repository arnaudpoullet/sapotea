//! From the carrier's warehouse to the customer.

use super::enums::{AttemptReason, DeliveryMode, ProblemKind, ShippingStatus, TransportMode};
use super::phone::Phone;
use super::request::{Address, Position};
use serde::{Deserialize, Serialize};
use strum::{AsRefStr, EnumString};
use uuid::Uuid;

/// Why a parcel can't go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "TEXT", rename_all = "snake_case"))]
pub enum Hold {
    /// The carrier or an admin reported one.
    Problem,
    /// The customer still has to pay for a heavier parcel.
    Difference,
    /// Too many home deliveries failed.
    Attempts,
}

/// Where a home is, without its phone number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Home {
    pub district: String,
    pub description: String,
    pub landmarks: String,
}

/// To print on the parcel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Label {
    /// Also the barcode.
    pub reference: String,
    pub carrier: String,
    /// The countries it leaves and reaches.
    pub origin: String,
    pub destination: String,
    pub mode: TransportMode,
    pub customer: String,
    pub city: String,
    pub home: Option<Home>,
    pub pickup_point: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Courier {
    pub user_id: Uuid,
    pub name: String,
}

/// A parcel in the destination country.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delivery {
    pub id: Uuid,
    pub reference: String,
    pub status: ShippingStatus,
    pub since: i64,
    pub delivery_mode: DeliveryMode,
    pub customer: String,
    pub city: String,
    pub pickup_point: Option<String>,
    /// Not for pickup points, like the next two.
    pub home: Option<Home>,
    pub position: Option<Position>,
    pub phone: Option<Phone>,
    pub courier: Option<Courier>,
    pub failed_attempts: i32,
    pub hold: Option<Hold>,
    /// After too many wrong codes.
    pub is_locked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Assignment {
    pub courier_id: Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryCode {
    pub code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FailedDelivery {
    pub reason: AttemptReason,
    /// May be empty.
    pub note: String,
}

/// What whoever hands the parcel over found.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryProblem {
    /// Not the wrong item: the carrier checked it.
    pub kind: ProblemKind,
    pub note: String,
}

/// As its customer sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomerShipping {
    pub status: ShippingStatus,
    pub since: i64,
    /// To give against the parcel, once it can be handed over.
    pub code: Option<String>,
}

/// An admin says that the parcel was delivered, without its code.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Override {
    pub reason: String,
}

/// An admin lets the courier try again.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Retry {
    /// If it was wrong. In the same city.
    pub address: Option<Address>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedAttempt {
    pub reason: AttemptReason,
    pub note: String,
    pub courier: Option<String>,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShippingEvent {
    pub status: ShippingStatus,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminShipping {
    pub status: ShippingStatus,
    pub expedition: Option<String>,
    pub courier: Option<String>,
    /// After too many failed attempts.
    pub is_held: bool,
    /// After too many wrong codes.
    pub is_locked: bool,
    /// Oldest first, like the next one.
    pub failures: Vec<FailedAttempt>,
    pub events: Vec<ShippingEvent>,
}
