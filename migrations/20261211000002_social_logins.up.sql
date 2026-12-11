CREATE TYPE social_provider AS ENUM ('google', 'facebook');

CREATE TABLE social_logins (
    provider social_provider NOT NULL,
    provider_user_id TEXT NOT NULL CHECK (provider_user_id <> ''),
    user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (provider, provider_user_id)
);

CREATE INDEX social_logins_user ON social_logins (user_id);
