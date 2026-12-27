-- Money and rates are decimals. Neither column has been deployed yet.
ALTER TABLE currencies ADD COLUMN per_euro NUMERIC(18, 6);
UPDATE currencies SET per_euro = per_euro_micros / 1000000.0;
ALTER TABLE currencies
    ALTER COLUMN per_euro SET NOT NULL,
    ADD CHECK (per_euro > 0),
    ADD CHECK (code <> 'EUR' OR (decimals = 2 AND per_euro = 1)),
    DROP COLUMN per_euro_micros;
