-- Alone: Postgres cannot use a new value in the transaction that adds it.
ALTER TYPE request_status ADD VALUE IF NOT EXISTS 'closed';
