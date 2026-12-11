use const_format::concatcp;

/// First URL segment of every front-office page, by language.
pub const SEGMENT_FR: &str = "fr";
pub const SEGMENT_EN: &str = "en";

pub const API_BASE: &str = "/api";

/// Relative paths, registered by the server.
pub const PATH_HEALTH: &str = "/health";

/// Absolute paths, used by clients.
pub const ABS_HEALTH: &str = concatcp!(API_BASE, PATH_HEALTH);

/// Where the server mounts each SPA. Must match `public_url` in its Trunk.toml.
pub const BACKOFFICE_MOUNT: &str = "/backoffice";
pub const ADMIN_MOUNT: &str = "/admin";
