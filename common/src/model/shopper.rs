use super::enums::ShopperStatus;
use super::phone::Phone;
use super::places::is_country_code;
use super::validation::is_valid_text;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopperApplication {
    /// Where they buy.
    pub country: String,
    pub presentation: String,
}

impl ShopperApplication {
    pub fn is_valid(&self) -> bool {
        is_country_code(&self.country) && !self.presentation.trim().is_empty() && is_valid_text(&self.presentation)
    }
}

/// A shopper organisation as admins see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shopper {
    pub organisation_id: Uuid,
    /// Shown to customers.
    pub name: String,
    pub status: ShopperStatus,
    pub application: ShopperApplication,
    /// The owner comes first.
    pub members: Vec<ShopperMember>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopperMember {
    pub user_id: Uuid,
    pub name: String,
    pub email: String,
    pub phone: Option<Phone>,
    pub owner: bool,
    pub suspended: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShopperDecision {
    pub status: ShopperStatus,
    /// What the admin read. Refused if it has changed since.
    pub application: ShopperApplication,
}

/// Whether one person's account is suspended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suspension {
    pub suspended: bool,
}

impl ShopperStatus {
    pub fn can_become(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Pending | Self::Rejected | Self::Suspended, Self::Approved) | (Self::Pending, Self::Rejected) | (Self::Approved, Self::Suspended)
        )
    }
}
