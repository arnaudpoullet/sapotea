-- Alone: Postgres cannot use a new value in the transaction that adds it.
ALTER TYPE payout_kind ADD VALUE 'balance';
