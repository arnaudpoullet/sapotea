CREATE TYPE offer_status AS ENUM ('live', 'reserved', 'expired', 'withdrawn', 'accepted', 'closed', 'cancelled');

CREATE TABLE offers (
    id UUID PRIMARY KEY,
    request_id UUID NOT NULL REFERENCES requests (id),
    shopper_id UUID NOT NULL REFERENCES shoppers (organisation_id),
    -- The member who made it. Customers never see who.
    created_by UUID NOT NULL REFERENCES users (id),
    status offer_status NOT NULL,
    -- What the shopper asks for everything, and the item's price for one, in this currency.
    currency TEXT NOT NULL REFERENCES currencies (code),
    price NUMERIC(12, 2) NOT NULL CHECK (price > 0),
    item_price NUMERIC(12, 2) NOT NULL CHECK (item_price > 0),
    -- The shopper's estimate of the whole parcel.
    goods_type_id UUID NOT NULL REFERENCES goods_types (id),
    package_size_id UUID NOT NULL REFERENCES package_sizes (id),
    weight_g INTEGER NOT NULL CHECK (weight_g > 0),
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX offers_one_live ON offers (request_id, shopper_id) WHERE status IN ('live', 'reserved');
CREATE UNIQUE INDEX offers_one_accepted ON offers (request_id) WHERE status = 'accepted';
CREATE INDEX offers_shopper ON offers (shopper_id, created_at DESC);

-- One price for each carrier and transport mode, fixed when the offer is made.
CREATE TABLE offer_options (
    id UUID PRIMARY KEY,
    offer_id UUID NOT NULL REFERENCES offers (id) ON DELETE CASCADE,
    organisation_id UUID NOT NULL REFERENCES organisations (id),
    mode transport_mode NOT NULL,
    -- How the carrier's price was found.
    rate_card_id UUID NOT NULL REFERENCES rate_cards (id),
    rate_card_version INTEGER NOT NULL,
    rule_position INTEGER NOT NULL,
    chargeable_g INTEGER,
    base NUMERIC(12, 2) NOT NULL CHECK (base >= 0),
    surcharge NUMERIC(12, 2) NOT NULL CHECK (surcharge >= 0),
    -- What the customer pays, in the offer's currency and in their own.
    total_euros NUMERIC(12, 2) NOT NULL CHECK (total_euros > 0),
    currency TEXT NOT NULL REFERENCES currencies (code),
    per_euro NUMERIC(18, 6) NOT NULL CHECK (per_euro > 0),
    total NUMERIC(18, 3) NOT NULL CHECK (total > 0),
    lead_days_min INTEGER NOT NULL CHECK (lead_days_min >= 0),
    lead_days_max INTEGER NOT NULL,
    CHECK (lead_days_min <= lead_days_max),
    UNIQUE (offer_id, organisation_id, mode)
);

ALTER TABLE requests
    ADD COLUMN accepted_option_id UUID REFERENCES offer_options (id),
    ADD CHECK ((accepted_option_id IS NOT NULL) = (status IN ('paid', 'confirmed', 'ordered', 'refunded')));
