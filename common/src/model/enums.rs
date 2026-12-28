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
    /// The customer paid an offer, which accepts it.
    Paid,
    /// The shopper found the goods in the shop.
    Confirmed,
    /// The shopper bought them.
    Ordered,
    /// Paid, but the shopper did not buy the goods, or the carrier lost them. The customer gets everything back.
    Refunded,
    /// The customer has the goods.
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "offer_status", rename_all = "snake_case"))]
pub enum OfferStatus {
    /// The customer may accept it.
    Live,
    /// The customer says they have paid it. It stays until an admin has checked.
    Reserved,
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

/// Who collects a payment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "payment_provider", rename_all = "snake_case"))]
pub enum PaymentProvider {
    /// A transfer that an admin checks.
    Manual,
    /// Pretends to be one, on a developer's machine.
    Stub,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "payment_status", rename_all = "snake_case"))]
pub enum PaymentStatus {
    /// The customer knows how to pay.
    Started,
    /// They say they have. An admin must check.
    Declared,
    /// The money arrived, and accepted the offer.
    Accepted,
    /// The money arrived too late, or not the right amount. It goes back.
    Refunded,
    /// Can no longer accept the offer. If it was declared, the money may still have arrived.
    Cancelled,
    /// An admin found no money.
    Rejected,
}

/// Why money leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "payout_kind", rename_all = "snake_case"))]
pub enum PayoutKind {
    /// To a shopper, to buy the goods.
    Advance,
    /// To a customer.
    Refund,
    /// To a shopper, once the carrier has checked the parcel.
    Balance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "payout_status", rename_all = "snake_case"))]
pub enum PayoutStatus {
    Due,
    Sent,
    Cancelled,
}

/// What a movement of money changes. Positive entries are what we hold, or what someone owes us.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "ledger_account", rename_all = "snake_case"))]
pub enum LedgerAccount {
    Cash,
    Customer,
    Shopper,
    Carrier,
    Commission,
}

/// Whose customer a carrier works for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "transport_source", rename_all = "snake_case"))]
pub enum TransportSource {
    Sapotea,
    /// The carrier's own. Later.
    Direct,
}

/// How far a parcel is, in order. It never goes back: a problem is a flag beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "parcel_status", rename_all = "snake_case"))]
pub enum ParcelStatus {
    /// The shopper bought the goods.
    Created,
    /// The store has sent it.
    AwaitingReception,
    /// It arrived, and nobody has checked it.
    DeliveredToWarehouse,
    /// The carrier checked it.
    Received,
}

/// A flight or a vessel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "expedition_status", rename_all = "snake_case"))]
pub enum ExpeditionStatus {
    Planned,
    Departed,
    Arrived,
}

/// How far a checked parcel is, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "shipping_status", rename_all = "snake_case"))]
pub enum ShippingStatus {
    /// It waits for its expedition to leave.
    Packing,
    Shipped,
    /// In the destination country.
    Arrived,
    /// With the courier, or on its way to the pickup point.
    Delivering,
    /// At the pickup point.
    Ready,
    Delivered,
}

/// Why a courier could not deliver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "attempt_reason", rename_all = "snake_case"))]
pub enum AttemptReason {
    Absent,
    Unreachable,
    WrongAddress,
}

/// What is wrong with a parcel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "problem_kind", rename_all = "snake_case"))]
pub enum ProblemKind {
    /// Or incomplete.
    WrongItem,
    Damaged,
    Lost,
}

/// How a problem ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "problem_outcome", rename_all = "snake_case"))]
pub enum ProblemOutcome {
    /// The carrier checked the parcel again, and it is fine.
    Checked,
    /// Another report took its place.
    Replaced,
    /// An admin let it go on.
    DeliveredAnyway,
    /// An admin gave the customer their money back.
    Refunded,
}

/// Who follows parcels from the store to the carrier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "tracking_provider", rename_all = "snake_case"))]
pub enum TrackingProvider {
    Trackingmore,
    /// Pretends to be one, on a developer's machine.
    Stub,
}

/// What the store's carrier says, whoever tells us.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "inbound_status", rename_all = "snake_case"))]
pub enum InboundStatus {
    /// Nothing yet.
    Waiting,
    Moving,
    Delivered,
    /// Not delivered, sent back, or no news for long.
    Problem,
}

/// What becomes of the price that a heavier parcel adds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "difference_status", rename_all = "snake_case"))]
pub enum DifferenceStatus {
    Due,
    Paid,
    /// Too small for a transfer: Sapotea pays it.
    Absorbed,
    /// The carrier corrected the weight.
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
