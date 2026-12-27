ALTER TABLE settings ADD COLUMN max_open_requests INTEGER NOT NULL DEFAULT 5 CHECK (max_open_requests > 0);
