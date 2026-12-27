CREATE TYPE site_kind AS ENUM ('office', 'warehouse', 'hub', 'pickup_point');
CREATE TYPE site_status AS ENUM ('pending', 'active', 'inactive');

CREATE TABLE sites (
    id UUID PRIMARY KEY,
    -- Pickup points belong to no carrier. See carrier_sites.
    organisation_id UUID REFERENCES organisations (id),
    kind site_kind NOT NULL,
    name TEXT NOT NULL CHECK (name <> ''),
    city_id UUID NOT NULL REFERENCES cities (id),
    address TEXT NOT NULL CHECK (address <> ''),
    landmarks TEXT NOT NULL,
    phone TEXT CHECK (phone ~ '^\+[1-9][0-9]{6,14}$'),
    status site_status NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((organisation_id IS NULL) = (kind = 'pickup_point')),
    CHECK (status <> 'pending' OR kind = 'pickup_point')
);

CREATE INDEX sites_organisation ON sites (organisation_id);
CREATE INDEX sites_city ON sites (city_id);

-- The carriers that use a pickup point.
CREATE TABLE carrier_sites (
    organisation_id UUID NOT NULL REFERENCES organisations (id) ON DELETE CASCADE,
    site_id UUID NOT NULL REFERENCES sites (id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (organisation_id, site_id)
);

CREATE INDEX carrier_sites_site ON carrier_sites (site_id);

-- Explicit, so that a member whose last site disappears sees none, rather than all.
ALTER TABLE memberships ADD COLUMN all_sites BOOLEAN NOT NULL DEFAULT true;
ALTER TABLE memberships ALTER COLUMN all_sites DROP DEFAULT;
ALTER TABLE invitations ADD COLUMN all_sites BOOLEAN NOT NULL DEFAULT true;
ALTER TABLE invitations ALTER COLUMN all_sites DROP DEFAULT;

CREATE TABLE membership_sites (
    organisation_id UUID NOT NULL,
    user_id UUID NOT NULL,
    site_id UUID NOT NULL REFERENCES sites (id) ON DELETE CASCADE,
    PRIMARY KEY (organisation_id, user_id, site_id),
    FOREIGN KEY (organisation_id, user_id) REFERENCES memberships (organisation_id, user_id) ON DELETE CASCADE
);

CREATE TABLE invitation_sites (
    invitation_id UUID NOT NULL REFERENCES invitations (id) ON DELETE CASCADE,
    site_id UUID NOT NULL REFERENCES sites (id) ON DELETE CASCADE,
    PRIMARY KEY (invitation_id, site_id)
);
