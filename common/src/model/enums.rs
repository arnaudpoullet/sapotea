use serde::{Deserialize, Serialize};
use strum::{AsRefStr, EnumIter, EnumString};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "TEXT", rename_all = "lowercase"))]
pub enum Locale {
    #[default]
    Fr,
    En,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "organisation_kind", rename_all = "snake_case"))]
pub enum OrganisationKind {
    /// Carries parcels.
    Carrier,
    /// Buys for customers.
    Shopper,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "organisation_role", rename_all = "snake_case"))]
pub enum OrganisationRole {
    /// Runs the organisation. Each has one.
    Owner,
    /// Receives, checks, packs and ships.
    Operations,
    Finance,
    /// Answers customers. Changes nothing.
    Support,
    /// Hands parcels over at a pickup point.
    PickupPoint,
    /// Delivers to homes.
    Courier,
    /// Helps the owner of a shopper organisation. The roles above are for carriers.
    Associate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "site_kind", rename_all = "snake_case"))]
pub enum SiteKind {
    Office,
    Warehouse,
    Hub,
    /// Where customers collect parcels. Never belongs to one carrier, so that several can share it.
    PickupPoint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "site_status", rename_all = "snake_case"))]
pub enum SiteStatus {
    /// A pickup point that a carrier suggested, and that no admin has approved.
    Pending,
    Active,
    Inactive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "social_provider", rename_all = "snake_case"))]
pub enum SocialProvider {
    Google,
    Facebook,
}

/// How a parcel reaches the customer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "delivery_mode", rename_all = "snake_case"))]
pub enum DeliveryMode {
    Home,
    PickupPoint,
}

/// How a parcel crosses the border. The customer chooses, because it sets the price and the delay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "transport_mode", rename_all = "snake_case"))]
pub enum TransportMode {
    Air,
    Sea,
}

/// What a rate's price is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "rate_method", rename_all = "snake_case"))]
pub enum RateMethod {
    /// The parcel, whatever it weighs.
    Flat,
    /// Each kilogram.
    Weight,
    /// Each kilogram of the weight that its volume stands for.
    VolumetricWeight,
    /// Each kilogram of the higher of the two.
    GreaterWeight,
    /// Each cubic metre.
    Volume,
}

/// What a surcharge's amount means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "surcharge_kind", rename_all = "snake_case"))]
pub enum SurchargeKind {
    Fixed,
    /// Of the price before surcharges: 10 is 10%.
    Percent,
    PerKg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "shopper_status", rename_all = "snake_case"))]
pub enum ShopperStatus {
    /// Applied, and no admin has decided yet.
    Pending,
    Approved,
    /// May apply again.
    Rejected,
    /// May not.
    Suspended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "request_status", rename_all = "snake_case"))]
pub enum RequestStatus {
    /// Shoppers may make offers.
    Open,
    /// Nobody made an offer that the customer accepted in time.
    Expired,
    /// By its customer.
    Cancelled,
    /// The customer accepted an offer.
    AwaitingPayment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "offer_status", rename_all = "snake_case"))]
pub enum OfferStatus {
    /// The customer may accept it.
    Live,
    /// Its 24 hours are over.
    Expired,
    /// By its shopper, or because an admin suspended them.
    Withdrawn,
    Accepted,
    /// The customer chose another offer.
    Closed,
    /// The customer cancelled the request.
    Cancelled,
}

impl SocialProvider {
    /// A brand, so the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Facebook => "Facebook",
        }
    }
}

impl Locale {
    /// The first supported language in an `Accept-Language` header, else the default.
    /// Browsers list languages in order of preference, so weights are ignored.
    pub fn from_accept_language(header: &str) -> Self {
        header
            .split(',')
            .filter_map(|entry| entry.split([';', '-']).next())
            .find_map(|language| language.trim().to_ascii_lowercase().parse().ok())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::Locale;

    #[test]
    fn picks_the_first_supported_language() {
        assert_eq!(Locale::from_accept_language("en-GB,en;q=0.9,fr;q=0.8"), Locale::En);
        assert_eq!(Locale::from_accept_language("nl, fr-BE;q=0.8, en;q=0.5"), Locale::Fr);
    }

    #[test]
    fn falls_back_to_french() {
        assert_eq!(Locale::from_accept_language(""), Locale::Fr);
        assert_eq!(Locale::from_accept_language("de, *;q=0.1"), Locale::Fr);
    }
}
