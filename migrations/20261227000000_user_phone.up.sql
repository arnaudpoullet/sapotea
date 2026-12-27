-- E.164. NULL: accounts created through a provider start without one.
-- Not unique: relatives may share a number.
ALTER TABLE users ADD COLUMN phone TEXT CHECK (phone ~ '^\+[1-9][0-9]{6,14}$');
