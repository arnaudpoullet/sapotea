//! What customers ask for.

use super::enums::{DeliveryMode, OfferStatus, RequestStatus};
use super::offer::OfferOption;
use super::order::AdminOrder;
use super::parcel::{CustomerParcel, OwnDifference};
use super::payment::OwnPayment;
use super::phone::Phone;
use super::places::City;
use super::validation::{is_valid_name, is_valid_text};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use strum::{AsRefStr, EnumIter, EnumString};
use uuid::Uuid;

const QUANTITIES: std::ops::RangeInclusive<i32> = 1..=99;
const MAX_LATITUDE_E6: i32 = 90_000_000;
const MAX_LONGITUDE_E6: i32 = 180_000_000;

/// In millionths of a degree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub latitude_e6: i32,
    pub longitude_e6: i32,
}

/// Many streets have no name or number, so words and a position complete it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Address {
    pub city_id: Uuid,
    pub district: String,
    pub description: String,
    pub landmarks: String,
    pub position: Option<Position>,
    pub phone: Phone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Destination {
    Home(Address),
    PickupPoint(Uuid),
}

impl Destination {
    pub fn mode(&self) -> DeliveryMode {
        match self {
            Self::Home(_) => DeliveryMode::Home,
            Self::PickupPoint(_) => DeliveryMode::PickupPoint,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewRequest {
    pub store_id: Uuid,
    pub url: String,
    pub product: String,
    /// Size, colour, and so on, in the customer's words.
    pub variant: String,
    pub quantity: i32,
    pub destination: Destination,
}

impl NewRequest {
    /// The link is checked against the store.
    pub fn is_valid(&self) -> bool {
        is_valid_name(&self.product) && is_valid_text(&self.variant) && QUANTITIES.contains(&self.quantity) && self.destination.is_valid()
    }
}

impl Destination {
    pub fn is_valid(&self) -> bool {
        let Self::Home(address) = self else {
            return true;
        };
        let on_earth = |position: Position| position.latitude_e6.unsigned_abs() <= MAX_LATITUDE_E6.unsigned_abs() && position.longitude_e6.unsigned_abs() <= MAX_LONGITUDE_E6.unsigned_abs();
        is_valid_name(&address.district) && !address.description.trim().is_empty() && is_valid_text(&address.description) && is_valid_text(&address.landmarks) && address.position.is_none_or(on_earth)
    }
}

/// A request as its customer sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub id: Uuid,
    pub reference: String,
    pub status: RequestStatus,
    /// Unix time in seconds, like every other time here.
    pub status_since: i64,
    pub open_until: i64,
    pub created_at: i64,
    pub store: String,
    pub city: String,
    /// The pickup point's name.
    pub pickup_point: Option<String>,
    /// The request that replaced it, if the customer sent it again.
    pub resubmitted_as: Option<Uuid>,
    pub details: NewRequest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestEvent {
    pub status: RequestStatus,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestHistory {
    pub request: Request,
    /// Oldest first.
    pub events: Vec<RequestEvent>,
    /// The last one that they say they made.
    pub payment: Option<OwnPayment>,
    /// Once the goods are bought.
    pub parcel: Option<CustomerParcel>,
    /// Not what we pay ourselves.
    pub difference: Option<OwnDifference>,
}

/// A request as shoppers see it: nothing that tells who the customer is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenRequest {
    pub id: Uuid,
    pub store_id: Uuid,
    pub store: String,
    pub country: String,
    pub url: String,
    pub product: String,
    pub variant: String,
    pub quantity: i32,
    pub city: String,
    pub delivery_mode: DeliveryMode,
    pub open_until: i64,
    /// Whether this shopper organisation has a live offer for it.
    pub offered: bool,
}

/// What an admin may have to look into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum RequestFlag {
    /// The carrier or an admin reported one that is not solved.
    Problem,
    /// The shopper bought the goods, and gave no tracking link. No parcel arrived either.
    Untracked,
    /// Too many failed home deliveries or wrong codes.
    DeliveryBlocked,
    /// Their customer is suspended, and still has to pay for a heavier parcel.
    SuspendedCustomer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlagCount {
    pub flag: RequestFlag,
    pub count: i64,
}

/// A request in the admin's list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminRequest {
    pub id: Uuid,
    pub reference: String,
    pub status: RequestStatus,
    pub status_since: i64,
    pub product: String,
    pub store: String,
    pub city: String,
    pub customer: String,
    pub live_offers: i64,
    pub flag: Option<RequestFlag>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminRequestDetail {
    pub request: Request,
    pub customer: String,
    pub customer_email: String,
    pub customer_phone: Option<Phone>,
    pub customer_id: Uuid,
    pub customer_suspended: bool,
    /// Oldest first.
    pub events: Vec<RequestEvent>,
    /// Newest first.
    pub offers: Vec<AdminOffer>,
    pub accepted_option_id: Option<Uuid>,
    pub order: Option<AdminOrder>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminOffer {
    pub id: Uuid,
    pub shopper: String,
    /// The member who made it.
    pub made_by: String,
    pub status: OfferStatus,
    pub price: Decimal,
    pub item_price: Decimal,
    pub weight_g: i32,
    pub expires_at: i64,
    pub options: Vec<OfferOption>,
}

/// A city that a carrier delivers in, and how.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DestinationOption {
    pub city: City,
    pub home: bool,
    pub pickup_points: Vec<PickupPoint>,
}

impl DestinationOption {
    pub fn serves(&self, destination: &Destination) -> bool {
        match destination {
            Destination::Home(address) => self.home && self.city.id == address.city_id,
            Destination::PickupPoint(id) => self.pickup_points.iter().any(|point| point.id == *id),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickupPoint {
    pub id: Uuid,
    pub name: String,
    pub address: String,
    pub landmarks: String,
}
