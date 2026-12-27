CREATE TYPE transport_mode AS ENUM ('air', 'sea');
CREATE TYPE rate_method AS ENUM ('flat', 'weight', 'volumetric_weight', 'greater_weight', 'volume');
CREATE TYPE surcharge_kind AS ENUM ('fixed', 'percent', 'per_kg');

-- Shared by every carrier, so that one offer can be priced for each of them.
-- Never deleted: rates and offers refer to them.
CREATE TABLE goods_types (
    id UUID PRIMARY KEY,
    active BOOLEAN NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE goods_type_names (
    goods_type_id UUID NOT NULL REFERENCES goods_types (id) ON DELETE CASCADE,
    locale TEXT NOT NULL,
    name TEXT NOT NULL CHECK (name <> ''),
    PRIMARY KEY (goods_type_id, locale)
);

CREATE TABLE package_sizes (
    id UUID PRIMARY KEY,
    length_mm INTEGER NOT NULL CHECK (length_mm > 0),
    width_mm INTEGER NOT NULL CHECK (width_mm > 0),
    height_mm INTEGER NOT NULL CHECK (height_mm > 0),
    max_weight_g INTEGER NOT NULL CHECK (max_weight_g > 0),
    active BOOLEAN NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE package_size_names (
    package_size_id UUID NOT NULL REFERENCES package_sizes (id) ON DELETE CASCADE,
    locale TEXT NOT NULL,
    name TEXT NOT NULL CHECK (name <> ''),
    PRIMARY KEY (package_size_id, locale)
);

CREATE TABLE rate_cards (
    id UUID PRIMARY KEY,
    organisation_id UUID NOT NULL REFERENCES organisations (id),
    version INTEGER NOT NULL DEFAULT 1,
    origin TEXT NOT NULL REFERENCES countries (code),
    destination TEXT NOT NULL REFERENCES countries (code),
    mode transport_mode NOT NULL,
    currency TEXT NOT NULL REFERENCES currencies (code),
    valid_from TIMESTAMPTZ NOT NULL,
    valid_until TIMESTAMPTZ CHECK (valid_until > valid_from),
    -- From the carrier's reception to the arrival in the destination country.
    lead_days_min INTEGER NOT NULL CHECK (lead_days_min >= 0),
    lead_days_max INTEGER NOT NULL CHECK (lead_days_max <= 365),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (lead_days_min <= lead_days_max)
);

CREATE INDEX rate_cards_route ON rate_cards (organisation_id, origin, destination, mode, valid_from DESC);

CREATE TABLE rate_rules (
    rate_card_id UUID NOT NULL REFERENCES rate_cards (id) ON DELETE CASCADE,
    -- The first rule that fits a parcel gives its price.
    position INTEGER NOT NULL,
    goods_type_id UUID REFERENCES goods_types (id),
    max_weight_g INTEGER CHECK (max_weight_g > 0),
    max_side_mm INTEGER CHECK (max_side_mm > 0),
    method rate_method NOT NULL,
    -- For the parcel, a kilogram or a cubic metre, depending on the method.
    price NUMERIC(12, 2) NOT NULL CHECK (price > 0),
    divisor INTEGER CHECK (divisor > 0),
    minimum NUMERIC(12, 2) NOT NULL CHECK (minimum >= 0),
    round_up_to_g INTEGER NOT NULL CHECK (round_up_to_g > 0),
    PRIMARY KEY (rate_card_id, position),
    CHECK ((divisor IS NOT NULL) = (method IN ('volumetric_weight', 'greater_weight')))
);

CREATE TABLE surcharges (
    rate_card_id UUID NOT NULL REFERENCES rate_cards (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    name TEXT NOT NULL CHECK (name <> ''),
    kind surcharge_kind NOT NULL,
    -- Money, or a percentage: 10 is 10%.
    amount NUMERIC(12, 2) NOT NULL CHECK (amount >= 0),
    delivery_mode delivery_mode,
    city_id UUID REFERENCES cities (id),
    PRIMARY KEY (rate_card_id, position)
);

-- A start that admins can edit.
WITH named (name_fr, name_en) AS (
    VALUES
        ('Vêtements et chaussures', 'Clothing and shoes'),
        ('Parfums et cosmétiques', 'Perfume and cosmetics'),
        ('Petit électroménager', 'Small appliances'),
        ('Meubles', 'Furniture'),
        ('Télévisions', 'Televisions'),
        ('Autre', 'Other')
), created AS (
    SELECT gen_random_uuid() AS id, name_fr, name_en FROM named
), types AS (
    INSERT INTO goods_types (id, active) SELECT id, true FROM created RETURNING id
)
INSERT INTO goods_type_names (goods_type_id, locale, name)
SELECT id, 'fr', name_fr FROM created UNION ALL SELECT id, 'en', name_en FROM created;

WITH sized (name_fr, name_en, length_mm, width_mm, height_mm, max_weight_g) AS (
    VALUES
        ('Petit', 'Small', 350, 250, 150, 2000),
        ('Moyen', 'Medium', 450, 350, 250, 5000),
        ('Grand', 'Large', 600, 400, 400, 15000),
        ('Très grand', 'Extra large', 1200, 600, 600, 30000)
), created AS (
    SELECT gen_random_uuid() AS id, * FROM sized
), sizes AS (
    INSERT INTO package_sizes (id, length_mm, width_mm, height_mm, max_weight_g, active)
    SELECT id, length_mm, width_mm, height_mm, max_weight_g, true FROM created RETURNING id
)
INSERT INTO package_size_names (package_size_id, locale, name)
SELECT id, 'fr', name_fr FROM created UNION ALL SELECT id, 'en', name_en FROM created;
