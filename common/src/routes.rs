use const_format::concatcp;
use uuid::Uuid;

/// First URL segment of every front-office page, by language.
pub const SEGMENT_FR: &str = "fr";
pub const SEGMENT_EN: &str = "en";

/// Front-office pages that the SPAs link to.
pub const SEGMENT_FORGOT_FR: &str = "mot-de-passe-oublie";
pub const SEGMENT_FORGOT_EN: &str = "forgot-password";
pub const SEGMENT_REGISTER_FR: &str = "inscription";
pub const SEGMENT_REGISTER_EN: &str = "register";
pub const PAGE_REGISTER_FR: &str = concatcp!("/", SEGMENT_FR, "/", SEGMENT_REGISTER_FR);
pub const PAGE_REGISTER_EN: &str = concatcp!("/", SEGMENT_EN, "/", SEGMENT_REGISTER_EN);
pub const PAGE_FORGOT_FR: &str = concatcp!("/", SEGMENT_FR, "/", SEGMENT_FORGOT_FR);
pub const PAGE_FORGOT_EN: &str = concatcp!("/", SEGMENT_EN, "/", SEGMENT_FORGOT_EN);

pub const API_BASE: &str = "/api";

/// Relative paths, registered by the server.
pub const PATH_HEALTH: &str = "/health";

pub const AUTH_BASE: &str = "/auth";
pub const PATH_REGISTER: &str = "/register";
pub const PATH_CONFIRM: &str = "/confirm";
pub const PATH_RESEND_CONFIRMATION: &str = "/confirm/resend";
pub const PATH_LOGIN: &str = "/login";
pub const PATH_LOGOUT: &str = "/logout";
pub const PATH_FORGOT_PASSWORD: &str = "/password/forgot";
pub const PATH_RESET_PASSWORD: &str = "/password/reset";
pub const BACKOFFICE_BASE: &str = "/backoffice";
pub const ADMIN_BASE: &str = "/admin";
/// The signed-in user, if allowed into the group it is nested in.
pub const PATH_ME: &str = "/me";

/// Back-office
pub const PATH_ACCEPT_INVITATION: &str = "/invitations/{invitation_id}/accept";
/// The paths below it are nested in it.
pub const PATH_ORGANISATION: &str = "/organisations/{organisation_id}";
pub const PATH_TEAM: &str = "/team";
pub const PATH_INVITATIONS: &str = "/invitations";
pub const PATH_INVITATION: &str = "/invitations/{invitation_id}";
pub const PATH_MEMBER: &str = "/members/{user_id}";

/// Admin
pub const PATH_ORGANISATIONS: &str = "/organisations";
pub const PATH_OWNER_INVITATION: &str = "/organisations/{organisation_id}/owner-invitation";

/// Absolute paths, used by clients.
pub const ABS_ADMIN_ORGANISATIONS: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_ORGANISATIONS);
pub const ABS_REGISTER: &str = concatcp!(API_BASE, AUTH_BASE, PATH_REGISTER);
pub const ABS_CONFIRM: &str = concatcp!(API_BASE, AUTH_BASE, PATH_CONFIRM);
pub const ABS_RESEND_CONFIRMATION: &str = concatcp!(API_BASE, AUTH_BASE, PATH_RESEND_CONFIRMATION);
pub const ABS_LOGIN: &str = concatcp!(API_BASE, AUTH_BASE, PATH_LOGIN);
pub const ABS_LOGOUT: &str = concatcp!(API_BASE, AUTH_BASE, PATH_LOGOUT);
pub const ABS_FORGOT_PASSWORD: &str = concatcp!(API_BASE, AUTH_BASE, PATH_FORGOT_PASSWORD);
pub const ABS_RESET_PASSWORD: &str = concatcp!(API_BASE, AUTH_BASE, PATH_RESET_PASSWORD);
pub const ABS_BACKOFFICE_ME: &str = concatcp!(API_BASE, BACKOFFICE_BASE, PATH_ME);
pub const ABS_ADMIN_ME: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_ME);
pub const ABS_HEALTH: &str = concatcp!(API_BASE, PATH_HEALTH);

/// Where the server mounts each SPA. Must match `public_url` in its Trunk.toml.
pub const BACKOFFICE_MOUNT: &str = "/backoffice";
pub const ADMIN_MOUNT: &str = "/admin";

pub fn abs_accept_invitation(invitation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, "", PATH_ACCEPT_INVITATION, &[invitation_id])
}

pub fn abs_team(organisation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_TEAM, &[organisation_id])
}

pub fn abs_invitations(organisation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_INVITATIONS, &[organisation_id])
}

pub fn abs_invitation(organisation_id: Uuid, invitation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_INVITATION, &[organisation_id, invitation_id])
}

pub fn abs_member(organisation_id: Uuid, user_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_MEMBER, &[organisation_id, user_id])
}

pub fn abs_owner_invitation(organisation_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_OWNER_INVITATION, &[organisation_id])
}

/// Replaces each `{parameter}` of a route, in order.
fn fill(base: &str, parent: &str, path: &str, ids: &[Uuid]) -> String {
    let mut ids = ids.iter();
    let segments = [API_BASE, base, parent, path].concat();
    let filled: Vec<String> = segments
        .split('/')
        .map(|segment| match segment.starts_with('{') {
            true => ids.next().expect("one id per parameter").to_string(),
            false => segment.to_owned(),
        })
        .collect();
    filled.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_parameters_in_order() {
        let (organisation, user) = (Uuid::from_u128(1), Uuid::from_u128(2));
        assert_eq!(abs_member(organisation, user), format!("/api/backoffice/organisations/{organisation}/members/{user}"));
        assert_eq!(abs_accept_invitation(user), format!("/api/backoffice/invitations/{user}/accept"));
    }
}
