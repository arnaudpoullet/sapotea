//! The flights and vessels that carry parcels between two countries.

use super::enums::{DeliveryMode, ExpeditionStatus, ShippingStatus, TransportMode};
use super::shipping::Hold;
use super::validation::is_valid_name;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpeditionDetails {
    pub mode: TransportMode,
    /// Countries.
    pub origin: String,
    pub destination: String,
    /// A flight, an air waybill or a bill of lading.
    pub reference: String,
    /// As planned, in Unix time.
    pub departs_at: i64,
    pub arrives_at: i64,
}

impl ExpeditionDetails {
    pub fn is_valid(&self) -> bool {
        is_valid_name(&self.reference) && self.origin != self.destination && self.departs_at >= 0 && (self.departs_at..=MAX_TIME).contains(&self.arrives_at)
    }
}

/// The end of the year 9999, which Postgres can store.
const MAX_TIME: i64 = 253_402_300_799;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Expedition {
    pub id: Uuid,
    pub details: ExpeditionDetails,
    pub status: ExpeditionStatus,
    pub departed_at: Option<i64>,
    pub arrived_at: Option<i64>,
    pub parcels: i64,
}

/// In an expedition, or ready to join one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpeditionParcel {
    pub item_id: Uuid,
    pub reference: String,
    pub product: String,
    pub quantity: i32,
    pub weight_g: Option<i32>,
    pub city: String,
    pub delivery_mode: DeliveryMode,
    /// Once it joined one.
    pub status: Option<ShippingStatus>,
    /// Why it can't leave.
    pub hold: Option<Hold>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpeditionContent {
    pub expedition: Expedition,
    pub parcels: Vec<ExpeditionParcel>,
    /// What can still join, while it is planned.
    pub candidates: Vec<ExpeditionParcel>,
}
