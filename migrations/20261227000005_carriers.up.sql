CREATE TYPE delivery_mode AS ENUM ('home', 'pickup_point');

-- Where a carrier delivers, how, and how fast.
CREATE TABLE delivery_zones (
    organisation_id UUID NOT NULL REFERENCES organisations (id) ON DELETE CASCADE,
    city_id UUID NOT NULL REFERENCES cities (id),
    mode delivery_mode NOT NULL,
    lead_days_min INTEGER NOT NULL CHECK (lead_days_min >= 0),
    lead_days_max INTEGER NOT NULL CHECK (lead_days_max <= 365),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (organisation_id, city_id, mode),
    CHECK (lead_days_min <= lead_days_max)
);

CREATE INDEX delivery_zones_city ON delivery_zones (city_id, mode);

-- NULL: customers are not offered this carrier.
ALTER TABLE organisations ADD COLUMN activated_at TIMESTAMPTZ;
-- Shown first to customers.
ALTER TABLE organisations ADD COLUMN preferred BOOLEAN NOT NULL DEFAULT false;
