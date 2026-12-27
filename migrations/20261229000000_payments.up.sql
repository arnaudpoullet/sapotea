CREATE TYPE payment_provider AS ENUM ('manual', 'stub');
CREATE TYPE payment_status AS ENUM ('started', 'declared', 'accepted', 'refunded', 'cancelled', 'rejected');
CREATE TYPE payout_kind AS ENUM ('advance', 'refund');
CREATE TYPE payout_status AS ENUM ('due', 'sent', 'cancelled');
CREATE TYPE ledger_account AS ENUM ('cash', 'customer', 'shopper', 'carrier', 'commission');

-- Options that a carrier still delivers. Prices never change once an offer is made.
CREATE VIEW served_offer_options AS
SELECT p.id
FROM offer_options p
JOIN offers o ON o.id = p.offer_id
JOIN requests r ON r.id = o.request_id
JOIN organisations g ON g.id = p.organisation_id
WHERE g.activated_at IS NOT NULL
  AND EXISTS (SELECT 1 FROM delivery_zones z WHERE z.organisation_id = g.id AND z.city_id = r.city_id AND z.mode = r.delivery_mode)
  AND (r.pickup_point_id IS NULL OR EXISTS (
      SELECT 1 FROM carrier_sites c JOIN sites s ON s.id = c.site_id
      WHERE c.organisation_id = g.id AND s.id = r.pickup_point_id AND s.status = 'active'
  ));

-- What customers pay.
CREATE TABLE payments (
    id UUID PRIMARY KEY,
    request_id UUID NOT NULL REFERENCES requests (id),
    option_id UUID NOT NULL REFERENCES offer_options (id),
    provider payment_provider NOT NULL,
    status payment_status NOT NULL,
    -- Where a manual transfer came from, so that a refund goes back there.
    payer_phone TEXT CHECK (payer_phone ~ '^\+[1-9][0-9]{6,14}$'),
    declared_at TIMESTAMPTZ,
    -- What really arrived, in the option's currency and in euros.
    received NUMERIC(18, 3) CHECK (received > 0),
    received_euros NUMERIC(12, 2),
    paid_at TIMESTAMPTZ,
    -- The provider's name for the transaction. Entering it twice is a mistake.
    provider_reference TEXT CHECK (provider_reference <> ''),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((status IN ('accepted', 'refunded'))
        = (received IS NOT NULL AND received_euros IS NOT NULL AND paid_at IS NOT NULL AND provider_reference IS NOT NULL)),
    CHECK (status <> 'declared' OR declared_at IS NOT NULL)
);

CREATE UNIQUE INDEX payments_one_active ON payments (request_id) WHERE status IN ('started', 'declared');
CREATE UNIQUE INDEX payments_one_accepted ON payments (request_id) WHERE status = 'accepted';
CREATE UNIQUE INDEX payments_reference ON payments (provider, provider_reference);
CREATE INDEX payments_request ON payments (request_id, created_at);

-- What the shopper has to do once a request is paid.
CREATE TABLE orders (
    request_id UUID PRIMARY KEY REFERENCES requests (id),
    shopper_id UUID NOT NULL REFERENCES organisations (id),
    -- To confirm and to buy.
    deadline TIMESTAMPTZ NOT NULL,
    -- As they were when the customer paid.
    commission_bps INTEGER NOT NULL,
    advance_bps INTEGER NOT NULL,
    price_tolerance_bps INTEGER NOT NULL,
    -- For one item, in euros: what the shopper found, and what an admin saw.
    item_price NUMERIC(12, 2) CHECK (item_price > 0),
    verified_price NUMERIC(12, 2) CHECK (verified_price > 0),
    -- What the shop calls the order.
    store_reference TEXT CHECK (store_reference <> '')
);

CREATE INDEX orders_shopper ON orders (shopper_id, deadline DESC);

-- Money that leaves, which an admin sends.
CREATE TABLE payouts (
    id UUID PRIMARY KEY,
    request_id UUID NOT NULL REFERENCES requests (id),
    kind payout_kind NOT NULL,
    status payout_status NOT NULL,
    -- The payment that a refund gives back.
    payment_id UUID UNIQUE REFERENCES payments (id),
    -- Whom an advance is for.
    shopper_id UUID REFERENCES organisations (id),
    amount NUMERIC(18, 3) NOT NULL CHECK (amount > 0),
    currency TEXT NOT NULL REFERENCES currencies (code),
    euros NUMERIC(12, 2) NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    sent_at TIMESTAMPTZ,
    sent_by UUID REFERENCES users (id) ON DELETE SET NULL,
    reference TEXT CHECK (reference <> ''),
    CHECK ((kind = 'refund') = (payment_id IS NOT NULL)),
    CHECK ((kind = 'advance') = (shopper_id IS NOT NULL)),
    CHECK ((status = 'sent') = (sent_at IS NOT NULL AND reference IS NOT NULL))
);

CREATE UNIQUE INDEX payouts_one_advance ON payouts (request_id) WHERE kind = 'advance';
CREATE INDEX payouts_status ON payouts (status, created_at);

-- Every movement of money, in euros. The entries of a movement sum to zero. Never changed.
CREATE TABLE ledger_entries (
    id UUID PRIMARY KEY,
    movement_id UUID NOT NULL,
    request_id UUID NOT NULL REFERENCES requests (id),
    account ledger_account NOT NULL,
    -- The shopper or the carrier.
    organisation_id UUID REFERENCES organisations (id),
    euros NUMERIC(12, 2) NOT NULL CHECK (euros <> 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((account IN ('shopper', 'carrier')) = (organisation_id IS NOT NULL))
);

CREATE INDEX ledger_entries_request ON ledger_entries (request_id);
CREATE INDEX ledger_entries_organisation ON ledger_entries (organisation_id);
