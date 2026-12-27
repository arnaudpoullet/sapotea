//! What a shopper does once a customer has paid.

use super::enums::{PayoutStatus, RequestStatus, TransportMode};
use super::money::is_valid_amount;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const EURO_DECIMALS: u32 = 2;

/// An order as its shopper sees it: nothing that tells who the customer is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    pub request_id: Uuid,
    /// To write on the parcel.
    pub reference: String,
    pub status: RequestStatus,
    pub store: String,
    pub url: String,
    pub product: String,
    pub variant: String,
    pub quantity: i32,
    /// What the shopper asked for everything, in euros.
    pub price: Decimal,
    /// To confirm and to buy, in Unix time.
    pub deadline: i64,
    pub store_reference: Option<String>,
    pub carrier: String,
    pub mode: TransportMode,
    /// The carrier's places in the store's country.
    pub ship_to: Vec<ShipTo>,
    pub advance: Option<Advance>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipTo {
    pub name: String,
    pub address: String,
    pub landmarks: String,
    pub city: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Advance {
    pub euros: Decimal,
    pub status: PayoutStatus,
}

/// The price of one item, in euros: what a shopper found, or what an admin saw.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemPrice {
    pub price: Decimal,
}

impl ItemPrice {
    pub fn is_valid(&self) -> bool {
        is_valid_amount(self.price, EURO_DECIMALS) && self.price > Decimal::ZERO
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Purchase {
    /// What the shop calls the order.
    pub store_reference: String,
}

/// An order as admins see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminOrder {
    pub deadline: i64,
    /// What the shopper found, for one item.
    pub item_price: Option<Decimal>,
    pub verified_price: Option<Decimal>,
    pub store_reference: Option<String>,
    pub advance: Option<Advance>,
}
