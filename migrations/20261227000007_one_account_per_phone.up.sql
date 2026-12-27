-- One account per verified number. Typed numbers don't count: anyone could block someone else's.
CREATE UNIQUE INDEX users_verified_phone ON users (phone) WHERE phone_verified_at IS NOT NULL;
