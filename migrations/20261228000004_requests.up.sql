CREATE TYPE request_status AS ENUM ('open', 'expired', 'cancelled', 'paid', 'confirmed', 'ordered', 'refunded');

CREATE TABLE stores (
    id UUID PRIMARY KEY,
    name TEXT NOT NULL CHECK (name <> ''),
    country TEXT NOT NULL REFERENCES countries (code),
    -- Links to products must lead to it, or to a subdomain.
    domain TEXT NOT NULL CHECK (domain ~ '^[a-z0-9-]+(\.[a-z0-9-]+)+$'),
    active BOOLEAN NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX stores_name ON stores (country, lower(name));

CREATE TABLE requests (
    id UUID PRIMARY KEY,
    -- What the customer writes on their payment.
    reference TEXT NOT NULL UNIQUE,
    customer_id UUID NOT NULL REFERENCES users (id),
    store_id UUID NOT NULL REFERENCES stores (id),
    url TEXT NOT NULL,
    product TEXT NOT NULL CHECK (product <> ''),
    variant TEXT NOT NULL,
    quantity INTEGER NOT NULL CHECK (quantity BETWEEN 1 AND 99),
    delivery_mode delivery_mode NOT NULL,
    city_id UUID NOT NULL REFERENCES cities (id),
    pickup_point_id UUID REFERENCES sites (id),
    -- The rest of the address, for home delivery.
    district TEXT,
    description TEXT,
    landmarks TEXT,
    latitude_e6 INTEGER CHECK (latitude_e6 BETWEEN -90000000 AND 90000000),
    longitude_e6 INTEGER CHECK (longitude_e6 BETWEEN -180000000 AND 180000000),
    phone TEXT CHECK (phone ~ '^\+[1-9][0-9]{6,14}$'),
    status request_status NOT NULL,
    status_since TIMESTAMPTZ NOT NULL DEFAULT now(),
    open_until TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- The request that replaced it, once expired. At most one.
    resubmitted_as UUID UNIQUE REFERENCES requests (id),
    CHECK ((pickup_point_id IS NOT NULL) = (delivery_mode = 'pickup_point')),
    CHECK ((delivery_mode = 'home') = (district IS NOT NULL AND description IS NOT NULL AND landmarks IS NOT NULL AND phone IS NOT NULL)),
    CHECK ((latitude_e6 IS NULL) = (longitude_e6 IS NULL))
);

CREATE INDEX requests_customer ON requests (customer_id, created_at DESC);
CREATE INDEX requests_status ON requests (status, status_since);

-- Every status a request went through.
CREATE TABLE request_events (
    id UUID PRIMARY KEY,
    request_id UUID NOT NULL REFERENCES requests (id) ON DELETE CASCADE,
    status request_status NOT NULL,
    -- Empty when the system did it.
    actor_id UUID REFERENCES users (id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX request_events_request ON request_events (request_id, created_at);
