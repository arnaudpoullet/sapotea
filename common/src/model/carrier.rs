use super::enums::DeliveryMode;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const MAX_LEAD_DAYS: i32 = 365;

/// Says that a carrier delivers in a city, how, and how fast once the parcel is in the country.
/// The transport itself is in the rate card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryZone {
    pub city_id: Uuid,
    pub mode: DeliveryMode,
    pub lead_days_min: i32,
    pub lead_days_max: i32,
}

impl DeliveryZone {
    pub fn is_valid(&self) -> bool {
        0 <= self.lead_days_min && self.lead_days_min <= self.lead_days_max && self.lead_days_max <= MAX_LEAD_DAYS
    }
}

/// What an admin decides about a carrier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarrierStatus {
    /// Whether customers are offered it.
    pub active: bool,
    /// Shown first to customers.
    pub preferred: bool,
}

/// A carrier that can deliver what a customer asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarrierOption {
    pub organisation_id: Uuid,
    pub name: String,
    pub preferred: bool,
    pub lead_days_min: i32,
    pub lead_days_max: i32,
}
