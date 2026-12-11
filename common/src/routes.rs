use const_format::concatcp;

/// First URL segment of every front-office page, by language.
pub const SEGMENT_FR: &str = "fr";
pub const SEGMENT_EN: &str = "en";

/// Front-office pages that the SPAs link to.
pub const SEGMENT_FORGOT_FR: &str = "mot-de-passe-oublie";
pub const SEGMENT_FORGOT_EN: &str = "forgot-password";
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

/// Absolute paths, used by clients.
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
