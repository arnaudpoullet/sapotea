use super::enums::{SiteKind, SiteStatus};
use super::phone::Phone;
use super::validation::{is_valid_name, is_valid_text};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteDetails {
    pub kind: SiteKind,
    pub name: String,
    pub city_id: Uuid,
    pub address: String,
    /// How to find it, where street addresses are not enough.
    pub landmarks: String,
    pub phone: Option<Phone>,
}

impl SiteDetails {
    pub fn is_valid(&self) -> bool {
        is_valid_name(&self.name) && !self.address.trim().is_empty() && is_valid_text(&self.address) && is_valid_text(&self.landmarks)
    }
}

/// A place where parcels are handled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Site {
    pub id: Uuid,
    /// `None` for pickup points, which carriers are linked to instead.
    pub organisation_id: Option<Uuid>,
    pub details: SiteDetails,
    pub status: SiteStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarrierName {
    pub id: Uuid,
    pub name: String,
}

/// A site as admins see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminSite {
    pub site: Site,
    /// Its owner, or the carriers linked to it.
    pub carriers: Vec<CarrierName>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Active {
    pub active: bool,
}
