CREATE TYPE expedition_status AS ENUM ('planned', 'departed', 'arrived');
CREATE TYPE shipping_status AS ENUM ('packing', 'shipped', 'arrived', 'delivering', 'ready', 'delivered');
CREATE TYPE attempt_reason AS ENUM ('absent', 'unreachable', 'wrong_address');

-- A flight or a vessel, with the parcels of many orders.
CREATE TABLE expeditions (
    id UUID PRIMARY KEY,
    organisation_id UUID NOT NULL REFERENCES organisations (id),
    mode transport_mode NOT NULL,
    origin TEXT NOT NULL REFERENCES countries (code),
    destination TEXT NOT NULL REFERENCES countries (code),
    -- The transporter's: a flight, an air waybill, a bill of lading.
    reference TEXT NOT NULL CHECK (reference <> ''),
    -- As planned.
    departs_at TIMESTAMPTZ NOT NULL,
    arrives_at TIMESTAMPTZ NOT NULL,
    status expedition_status NOT NULL DEFAULT 'planned',
    departed_at TIMESTAMPTZ,
    arrived_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (origin <> destination AND departs_at <= arrives_at),
    CHECK ((status = 'planned') = (departed_at IS NULL) AND (status = 'arrived') = (arrived_at IS NOT NULL))
);

CREATE INDEX expeditions_organisation ON expeditions (organisation_id, departs_at DESC);

-- What travels for an order, and what the customer receives.
CREATE TABLE shippings (
    id UUID PRIMARY KEY,
    transport_order_id UUID NOT NULL REFERENCES transport_orders (id),
    expedition_id UUID REFERENCES expeditions (id),
    status shipping_status NOT NULL DEFAULT 'packing',
    status_since TIMESTAMPTZ NOT NULL DEFAULT now(),
    courier_id UUID REFERENCES users (id) ON DELETE SET NULL,
    -- The code is computed from the version. It is never stored.
    code_version INTEGER NOT NULL DEFAULT 1,
    code_digits INTEGER NOT NULL,
    wrong_codes INTEGER NOT NULL DEFAULT 0,
    failed_attempts INTEGER NOT NULL DEFAULT 0,
    -- After too many failed attempts, until an admin decides.
    held_at TIMESTAMPTZ,
    delivered_at TIMESTAMPTZ,
    -- Why an admin said that it was delivered, without its code.
    override_reason TEXT CHECK (override_reason <> ''),
    CHECK (status = 'packing' OR expedition_id IS NOT NULL),
    CHECK ((status = 'delivered') = (delivered_at IS NOT NULL))
);

CREATE INDEX shippings_transport_order ON shippings (transport_order_id);
CREATE INDEX shippings_expedition ON shippings (expedition_id);
CREATE INDEX shippings_courier ON shippings (courier_id) WHERE status <> 'delivered';
CREATE INDEX shippings_delivered ON shippings (delivered_at) WHERE delivered_at IS NOT NULL;

-- The box that holds the items.
CREATE TABLE containers (
    id UUID PRIMARY KEY,
    shipping_id UUID NOT NULL REFERENCES shippings (id) ON DELETE CASCADE,
    barcode TEXT NOT NULL UNIQUE
);

CREATE INDEX containers_shipping ON containers (shipping_id);
ALTER TABLE items ADD COLUMN container_id UUID REFERENCES containers (id);

CREATE TABLE shipping_events (
    id UUID PRIMARY KEY,
    shipping_id UUID NOT NULL REFERENCES shippings (id) ON DELETE CASCADE,
    status shipping_status NOT NULL,
    expedition_id UUID REFERENCES expeditions (id),
    -- Empty when the system did it.
    actor_id UUID REFERENCES users (id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX shipping_events_shipping ON shipping_events (shipping_id, created_at);

-- Home deliveries that failed.
CREATE TABLE delivery_attempts (
    id UUID PRIMARY KEY,
    shipping_id UUID NOT NULL REFERENCES shippings (id) ON DELETE CASCADE,
    courier_id UUID REFERENCES users (id) ON DELETE SET NULL,
    reason attempt_reason NOT NULL,
    note TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX delivery_attempts_shipping ON delivery_attempts (shipping_id, created_at);

-- Who entered a code, and where. Never the code.
CREATE TABLE code_attempts (
    id UUID PRIMARY KEY,
    shipping_id UUID NOT NULL REFERENCES shippings (id) ON DELETE CASCADE,
    actor_id UUID REFERENCES users (id) ON DELETE SET NULL,
    site_id UUID REFERENCES sites (id),
    correct BOOLEAN NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX code_attempts_shipping ON code_attempts (shipping_id, created_at);

-- What we paid a carrier for a month of deliveries, in euros.
CREATE TABLE carrier_payments (
    id UUID PRIMARY KEY,
    organisation_id UUID NOT NULL REFERENCES organisations (id),
    month TEXT NOT NULL CHECK (month ~ '^[0-9]{4}-(0[1-9]|1[0-2])$'),
    euros NUMERIC(12, 2) NOT NULL,
    reference TEXT NOT NULL CHECK (reference <> ''),
    sent_by UUID REFERENCES users (id) ON DELETE SET NULL,
    sent_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (organisation_id, month)
);

-- A closed request keeps its option, like every status after the payment.
ALTER TABLE requests
    DROP CONSTRAINT requests_check3,
    ADD CONSTRAINT requests_check3 CHECK ((accepted_option_id IS NOT NULL) = (status NOT IN ('open', 'expired', 'cancelled')));

-- How a problem ended, for statistics. Empty while it is open, and for those that ended before we kept it.
CREATE TYPE problem_outcome AS ENUM ('checked', 'replaced', 'delivered_anyway', 'refunded');
ALTER TABLE problems ADD COLUMN outcome problem_outcome, ADD CHECK (outcome IS NULL OR closed_at IS NOT NULL);

-- Why a parcel can't go on, if anything.
CREATE VIEW holds AS
SELECT t.request_id,
       CASE WHEN EXISTS (SELECT 1 FROM items i JOIN problems p ON p.item_id = i.id AND p.closed_at IS NULL WHERE i.transport_order_id = t.id) THEN 'problem'
            WHEN EXISTS (SELECT 1 FROM price_differences d WHERE d.request_id = t.request_id AND d.status = 'due') THEN 'difference'
            WHEN EXISTS (SELECT 1 FROM shippings s WHERE s.transport_order_id = t.id AND s.held_at IS NOT NULL) THEN 'attempts'
       END AS hold
FROM transport_orders t
WHERE t.request_id IS NOT NULL;

-- Adds the deliveries that only an admin can unblock.
CREATE OR REPLACE VIEW flagged_requests AS
SELECT request_id, flag FROM (
    SELECT t.request_id,
           CASE WHEN EXISTS (SELECT 1 FROM items i JOIN problems p ON p.item_id = i.id AND p.closed_at IS NULL WHERE i.transport_order_id = t.id) THEN 'problem'
                WHEN r.status = 'ordered' AND EXISTS (
                    SELECT 1 FROM shippings s WHERE s.transport_order_id = t.id
                      AND (s.held_at IS NOT NULL OR s.wrong_codes >= (SELECT delivery_code_attempts FROM settings))) THEN 'delivery_blocked'
                WHEN EXISTS (SELECT 1 FROM items i WHERE i.transport_order_id = t.id AND i.status = 'created') THEN 'untracked'
                WHEN u.suspended_at IS NOT NULL AND EXISTS (
                    SELECT 1 FROM price_differences d WHERE d.request_id = t.request_id AND d.status = 'due') THEN 'suspended_customer'
           END AS flag
    FROM transport_orders t JOIN requests r ON r.id = t.request_id JOIN users u ON u.id = r.customer_id
) flagged
WHERE flag IS NOT NULL;
