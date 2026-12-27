use super::access::{Access, Permission};
use super::auth::AuthUser;
use super::enums::{Locale, OrganisationKind, ShopperStatus};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Who is using the back-office, and what they may reach in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackofficeMe {
    pub user: AuthUser,
    pub memberships: Vec<Membership>,
    pub invitations: Vec<ReceivedInvitation>,
}

impl BackofficeMe {
    /// The shopper organisation that the user applied for, if any. They may be a member of others.
    pub fn own_shopper(&self) -> Option<&Membership> {
        self.memberships.iter().find(|membership| membership.shopper.is_some() && membership.access.is_owner())
    }
}

/// An organisation the user belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Membership {
    pub organisation_id: Uuid,
    pub organisation_name: String,
    pub kind: OrganisationKind,
    /// `None` for a carrier.
    pub shopper: Option<ShopperStatus>,
    pub access: Access,
}

impl Membership {
    pub fn allows(&self, permission: Permission) -> bool {
        self.access.roles.iter().any(|role| role.allows(self.kind, permission))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceivedInvitation {
    pub id: Uuid,
    pub organisation_name: String,
    pub access: Access,
}

/// The people of one organisation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Team {
    pub members: Vec<Member>,
    pub invitations: Vec<SentInvitation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub user_id: Uuid,
    pub email: String,
    pub first_name: String,
    pub last_name: String,
    pub access: Access,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentInvitation {
    pub id: Uuid,
    pub email: String,
    pub access: Access,
}

/// A carrier as admins see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrganisationSummary {
    pub id: Uuid,
    pub name: String,
    pub owner_email: Option<String>,
    /// Set until the owner accepts.
    pub invited_owner_email: Option<String>,
    pub member_count: i64,
    /// Whether customers are offered it.
    pub active: bool,
    pub preferred: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateOrganisationRequest {
    pub name: String,
    pub owner: InviteRequest,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InviteMemberRequest {
    pub email: String,
    /// The email's language, unless the address has an account.
    pub locale: Locale,
    pub access: Access,
}

/// Invites an owner.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InviteRequest {
    pub email: String,
    /// The email's language, unless the address has an account.
    pub locale: Locale,
}
