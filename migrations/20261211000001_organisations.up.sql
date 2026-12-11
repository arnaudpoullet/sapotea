CREATE TYPE organisation_role AS ENUM ('owner', 'member');

CREATE TABLE organisations (
    id UUID PRIMARY KEY,
    name TEXT NOT NULL CHECK (name <> ''),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE memberships (
    organisation_id UUID NOT NULL REFERENCES organisations (id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    role organisation_role NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (organisation_id, user_id)
);

CREATE INDEX memberships_user ON memberships (user_id);
CREATE UNIQUE INDEX memberships_one_owner ON memberships (organisation_id) WHERE role = 'owner';

-- Deleted once accepted. Whoever confirmed the address may accept.
CREATE TABLE invitations (
    id UUID PRIMARY KEY,
    organisation_id UUID NOT NULL REFERENCES organisations (id) ON DELETE CASCADE,
    email TEXT NOT NULL CHECK (email <> ''),
    role organisation_role NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX invitations_email ON invitations (organisation_id, lower(email));
CREATE INDEX invitations_by_email ON invitations (lower(email));
CREATE UNIQUE INDEX invitations_one_owner ON invitations (organisation_id) WHERE role = 'owner';
