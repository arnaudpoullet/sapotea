-- Set once a WhatsApp message arrived from this number.
ALTER TABLE users ADD COLUMN phone_verified_at TIMESTAMPTZ;
ALTER TABLE users ADD CHECK (phone_verified_at IS NULL OR phone IS NOT NULL);

-- The code each user was last given to send us. A newer one replaces it.
CREATE TABLE phone_verifications (
    user_id UUID PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    code TEXT NOT NULL UNIQUE,
    expires_at TIMESTAMPTZ NOT NULL
);
