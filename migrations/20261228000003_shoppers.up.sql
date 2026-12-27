CREATE TYPE shopper_status AS ENUM ('pending', 'approved', 'rejected', 'suspended');

-- An organisation that buys for customers. Its first member applied, and owns it.
CREATE TABLE shoppers (
    organisation_id UUID PRIMARY KEY REFERENCES organisations (id) ON DELETE CASCADE,
    status shopper_status NOT NULL,
    -- Where they buy.
    country TEXT NOT NULL REFERENCES countries (code),
    presentation TEXT NOT NULL CHECK (presentation <> ''),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    status_since TIMESTAMPTZ NOT NULL DEFAULT now()
);
