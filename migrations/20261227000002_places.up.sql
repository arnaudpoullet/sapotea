CREATE TABLE currencies (
    code TEXT PRIMARY KEY CHECK (code ~ '^[A-Z]{3}$'),
    -- Digits after the decimal point: 2 for the euro, 0 for the CFA franc.
    decimals SMALLINT NOT NULL CHECK (decimals BETWEEN 0 AND 3),
    -- How many millionths of a unit one euro is worth.
    per_euro_micros BIGINT NOT NULL CHECK (per_euro_micros > 0),
    CHECK (code <> 'EUR' OR (decimals = 2 AND per_euro_micros = 1000000))
);

CREATE TABLE countries (
    code TEXT PRIMARY KEY CHECK (code ~ '^[A-Z]{2}$'),
    currency TEXT NOT NULL REFERENCES currencies (code),
    -- Whether goods can be bought there, and delivered there.
    origin BOOLEAN NOT NULL,
    destination BOOLEAN NOT NULL
);

CREATE TABLE country_names (
    country TEXT NOT NULL REFERENCES countries (code) ON DELETE CASCADE,
    locale TEXT NOT NULL,
    name TEXT NOT NULL CHECK (name <> ''),
    PRIMARY KEY (country, locale)
);

CREATE TABLE cities (
    id UUID PRIMARY KEY,
    country TEXT NOT NULL REFERENCES countries (code),
    name TEXT NOT NULL CHECK (name <> ''),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX cities_name ON cities (country, lower(name));

INSERT INTO currencies (code, decimals, per_euro_micros) VALUES ('EUR', 2, 1000000), ('XOF', 0, 655957000);
INSERT INTO countries (code, currency, origin, destination) VALUES ('FR', 'EUR', true, false), ('SN', 'XOF', false, true);
INSERT INTO country_names (country, locale, name)
VALUES ('FR', 'fr', 'France'), ('FR', 'en', 'France'), ('SN', 'fr', 'Sénégal'), ('SN', 'en', 'Senegal');
