CREATE TABLE users (
    id UUID PRIMARY KEY,
    email TEXT NOT NULL CHECK (email <> ''),
    -- NULL: the account only signs in through a provider.
    password_hash TEXT,
    first_name TEXT NOT NULL,
    last_name TEXT NOT NULL,
    locale TEXT NOT NULL CHECK (locale IN ('fr', 'en')),
    admin BOOLEAN NOT NULL DEFAULT false,
    -- Sessions and emailed links carry this number. Incrementing it revokes them all.
    auth_version INTEGER NOT NULL DEFAULT 0,
    confirmed_at TIMESTAMPTZ,
    suspended_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX users_email_key ON users (lower(email));

CREATE TABLE rate_limits (
    bucket TEXT NOT NULL,
    -- A keyed hash, so that no email or IP address is stored.
    key_hash BYTEA NOT NULL,
    window_start TIMESTAMPTZ NOT NULL,
    hits INTEGER NOT NULL,
    PRIMARY KEY (bucket, key_hash, window_start)
);

CREATE INDEX rate_limits_window_start ON rate_limits (window_start);
