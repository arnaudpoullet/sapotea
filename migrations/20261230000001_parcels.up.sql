CREATE TYPE transport_source AS ENUM ('sapotea', 'direct');
CREATE TYPE parcel_status AS ENUM ('created', 'awaiting_reception', 'delivered_to_warehouse', 'received');
CREATE TYPE problem_kind AS ENUM ('wrong_item', 'damaged', 'lost');
CREATE TYPE tracking_provider AS ENUM ('trackingmore', 'stub');
CREATE TYPE inbound_status AS ENUM ('waiting', 'moving', 'delivered', 'problem');
CREATE TYPE difference_status AS ENUM ('due', 'paid', 'absorbed', 'cancelled');

-- What a carrier has to carry. Its status is the least advanced one of its items.
CREATE TABLE transport_orders (
    id UUID PRIMARY KEY,
    source transport_source NOT NULL,
    -- Of a customer of ours. The carrier's own customers come later.
    request_id UUID UNIQUE REFERENCES requests (id),
    organisation_id UUID NOT NULL REFERENCES organisations (id),
    mode transport_mode NOT NULL,
    delivery_mode delivery_mode NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((source = 'sapotea') = (request_id IS NOT NULL))
);

CREATE INDEX transport_orders_organisation ON transport_orders (organisation_id, created_at);

-- A parcel that the carrier receives.
CREATE TABLE items (
    id UUID PRIMARY KEY,
    transport_order_id UUID NOT NULL REFERENCES transport_orders (id),
    status parcel_status NOT NULL,
    status_since TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Where it is, once a site has it.
    site_id UUID REFERENCES sites (id),
    -- As the carrier found it.
    goods_type_id UUID REFERENCES goods_types (id),
    package_size_id UUID REFERENCES package_sizes (id),
    weight_g INTEGER CHECK (weight_g > 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((goods_type_id IS NULL) = (package_size_id IS NULL) AND (goods_type_id IS NULL) = (weight_g IS NULL)),
    CHECK (status <> 'received' OR (weight_g IS NOT NULL AND site_id IS NOT NULL))
);

CREATE INDEX items_transport_order ON items (transport_order_id);
CREATE INDEX items_site ON items (site_id);

-- Every status and place an item went through.
CREATE TABLE item_events (
    id UUID PRIMARY KEY,
    item_id UUID NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    status parcel_status NOT NULL,
    site_id UUID REFERENCES sites (id),
    -- Empty when the system did it.
    actor_id UUID REFERENCES users (id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX item_events_item ON item_events (item_id, created_at);

-- A flag beside the status. It ends when the carrier checks the item again.
CREATE TABLE problems (
    id UUID PRIMARY KEY,
    item_id UUID NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    kind problem_kind NOT NULL,
    -- For the shopper.
    note TEXT NOT NULL CHECK (note <> ''),
    opened_by UUID REFERENCES users (id) ON DELETE SET NULL,
    opened_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    closed_by UUID REFERENCES users (id) ON DELETE SET NULL,
    closed_at TIMESTAMPTZ
);

CREATE UNIQUE INDEX problems_one_open ON problems (item_id) WHERE closed_at IS NULL;
CREATE INDEX problems_item ON problems (item_id, opened_at);

-- From the store to the carrier.
CREATE TABLE trackers (
    id UUID PRIMARY KEY,
    item_id UUID NOT NULL UNIQUE REFERENCES items (id) ON DELETE CASCADE,
    -- Empty when an admin only entered a number.
    url TEXT CHECK (url <> ''),
    number TEXT CHECK (number <> ''),
    -- The company that delivers it. Without it, the provider picks the likeliest.
    carrier TEXT CHECK (carrier <> ''),
    status inbound_status NOT NULL DEFAULT 'waiting',
    -- Who follows it, and what they call it. Two orders in one parcel share it.
    provider tracking_provider,
    provider_id TEXT CHECK (provider_id <> ''),
    -- By an admin, or because the provider cannot follow this number.
    stopped BOOLEAN NOT NULL DEFAULT false,
    checked_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((provider IS NULL) = (provider_id IS NULL)),
    CHECK (provider IS NULL OR number IS NOT NULL),
    CHECK (url IS NOT NULL OR number IS NOT NULL)
);

CREATE INDEX trackers_provider ON trackers (provider, provider_id);

-- What a customer owes for a parcel that is heavier than announced.
CREATE TABLE price_differences (
    id UUID PRIMARY KEY,
    request_id UUID NOT NULL REFERENCES requests (id),
    status difference_status NOT NULL,
    -- The carrier's new price, in euros.
    base NUMERIC(12, 2) NOT NULL CHECK (base >= 0),
    surcharge NUMERIC(12, 2) NOT NULL CHECK (surcharge >= 0),
    rule_position INTEGER NOT NULL,
    chargeable_g INTEGER,
    -- What it adds, in euros and in the customer's currency.
    euros NUMERIC(12, 2) NOT NULL CHECK (euros > 0),
    amount NUMERIC(18, 3) NOT NULL CHECK (amount > 0 OR status = 'absorbed'),
    currency TEXT NOT NULL REFERENCES currencies (code),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX price_differences_one ON price_differences (request_id) WHERE status <> 'cancelled';
CREATE INDEX price_differences_request ON price_differences (request_id, created_at);

-- A payment is for the offer, or for a difference.
ALTER TABLE payments ADD COLUMN difference_id UUID REFERENCES price_differences (id);
DROP INDEX payments_one_accepted;
CREATE UNIQUE INDEX payments_one_accepted ON payments (request_id) WHERE status = 'accepted' AND difference_id IS NULL;
CREATE UNIQUE INDEX payments_one_accepted_difference ON payments (difference_id) WHERE status = 'accepted';

ALTER TABLE payouts DROP CONSTRAINT payouts_check1;
ALTER TABLE payouts ADD CONSTRAINT payouts_check1 CHECK ((kind = 'refund') = (shopper_id IS NULL));
CREATE UNIQUE INDEX payouts_one_balance ON payouts (request_id) WHERE kind = 'balance';

-- The rates of the day, so that a heavier parcel is priced with them. Empty before this version.
ALTER TABLE offer_options ADD COLUMN rate_card JSONB;

-- A smaller price difference is not worth a transfer.
ALTER TABLE currencies ADD COLUMN min_difference NUMERIC(18, 3) NOT NULL DEFAULT 0 CHECK (min_difference >= 0);
UPDATE currencies SET min_difference = CASE code WHEN 'XOF' THEN 1000 ELSE 1.5 END WHERE code IN ('XOF', 'EUR');

-- What an admin may have to look into, at most one line for each request.
CREATE VIEW flagged_requests AS
SELECT t.request_id, CASE WHEN bool_or(p.id IS NOT NULL) THEN 'problem' ELSE 'untracked' END AS flag
FROM transport_orders t
JOIN items i ON i.transport_order_id = t.id
LEFT JOIN problems p ON p.item_id = i.id AND p.closed_at IS NULL
WHERE t.request_id IS NOT NULL AND (p.id IS NOT NULL OR i.status = 'created')
GROUP BY t.request_id;
