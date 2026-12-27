ALTER TABLE currencies ADD COLUMN per_euro_micros BIGINT;
UPDATE currencies SET per_euro_micros = per_euro * 1000000;
ALTER TABLE currencies
    ALTER COLUMN per_euro_micros SET NOT NULL,
    ADD CHECK (per_euro_micros > 0),
    ADD CHECK (code <> 'EUR' OR (decimals = 2 AND per_euro_micros = 1000000)),
    DROP COLUMN per_euro;
