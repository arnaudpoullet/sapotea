use super::access::Access;
use super::auth::AuthUser;
use super::enums::Locale;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Who is using the back-office, and what they may reach in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackofficeMe {
    pub user: AuthUser,
    pub memberships: Vec<Membership>,
    pub invitations: Vec<ReceivedInvitation>,
}

/// An organisation the user belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Membership {
    pub organisation_id: Uuid,
    pub organisation_name: String,
    pub access: Access,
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

/// An organisation as admins see it.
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
