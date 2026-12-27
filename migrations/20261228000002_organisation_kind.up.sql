CREATE TYPE organisation_kind AS ENUM ('carrier', 'shopper');
ALTER TABLE organisations ADD COLUMN kind organisation_kind NOT NULL DEFAULT 'carrier';
ALTER TABLE organisations
    ALTER COLUMN kind DROP DEFAULT,
    -- Only carriers are offered to customers.
    ADD CONSTRAINT organisations_active_carrier CHECK (kind = 'carrier' OR (activated_at IS NULL AND NOT preferred));
-- Customers tell shoppers apart by name.
CREATE UNIQUE INDEX organisations_shopper_name ON organisations (lower(name)) WHERE kind = 'shopper';
-- Helps the owner of a shopper organisation.
ALTER TYPE organisation_role ADD VALUE 'associate';
