use serde::{Deserialize, Serialize};
use strum::{AsRefStr, EnumIter, EnumString};
use uuid::Uuid;

/// What someone did, as kept in the audit log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, AsRefStr, EnumString, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[cfg_attr(feature = "server", derive(sqlx::Type), sqlx(type_name = "TEXT", rename_all = "snake_case"))]
pub enum AuditAction {
    SettingsChanged,
    OrganisationCreated,
    MemberInvited,
    InvitationCancelled,
    InvitationAccepted,
    MemberRemoved,
    MemberAccessChanged,
    CurrencySaved,
    CountrySaved,
    CityAdded,
    SiteCreated,
    SiteChanged,
    SiteActivated,
    SiteDeactivated,
    CarrierSiteLinked,
    CarrierSiteUnlinked,
    PickupPointSuggested,
    PickupPointApproved,
    PickupPointRejected,
    ZonesChanged,
    RateCardCreated,
    RateCardChanged,
    GoodsTypeSaved,
    PackageSizeSaved,
    CarrierStatusChanged,
    ShopperApproved,
    ShopperRejected,
    ShopperSuspended,
    AccountSuspended,
    AccountRestored,
    StoreSaved,
    PaymentReceived,
    PaymentRejected,
    PriceVerified,
    PayoutSent,
    TrackingChanged,
    TrackingStopped,
    ParcelLost,
    DifferenceWaived,
    ProblemEnded,
    LossRefunded,
    DeliveryCodeRenewed,
    DeliveryOverridden,
    DeliveryRetried,
    StatementPaid,
    PhoneChanged,
    PhoneVerified,
    PhoneReleased,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEntry {
    pub id: Uuid,
    /// Unix time in seconds.
    pub at: i64,
    /// Empty once the account is deleted.
    pub actor: Option<String>,
    pub action: AuditAction,
    pub organisation: Option<String>,
    pub site: Option<String>,
    /// The user it was done to, for actions on members.
    pub subject: Option<String>,
    pub detail: String,
}
