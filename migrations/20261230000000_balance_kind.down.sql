DROP INDEX payouts_one_advance;
ALTER TABLE payouts DROP CONSTRAINT payouts_check, DROP CONSTRAINT payouts_check1;
ALTER TYPE payout_kind RENAME TO payout_kind_new;
CREATE TYPE payout_kind AS ENUM ('advance', 'refund');
ALTER TABLE payouts ALTER COLUMN kind TYPE payout_kind USING kind::text::payout_kind;
DROP TYPE payout_kind_new;
ALTER TABLE payouts ADD CHECK ((kind = 'refund') = (payment_id IS NOT NULL)), ADD CHECK ((kind = 'advance') = (shopper_id IS NOT NULL));
CREATE UNIQUE INDEX payouts_one_advance ON payouts (request_id) WHERE kind = 'advance';
