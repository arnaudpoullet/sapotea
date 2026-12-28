-- People

CREATE TYPE social_provider AS ENUM ('google', 'facebook');

CREATE TABLE users (
    id UUID PRIMARY KEY,
    email TEXT NOT NULL CHECK (email <> ''),
    -- NULL: the account only signs in through a provider.
    password_hash TEXT,
    first_name TEXT NOT NULL,
    last_name TEXT NOT NULL,
    -- E.164. NULL: accounts created through a provider start without one.
    -- Unique once verified only: relatives may share a number.
    phone TEXT CHECK (phone ~ '^\+[1-9][0-9]{6,14}$'),
    -- Set once a WhatsApp message arrived from this number.
    phone_verified_at TIMESTAMPTZ,
    locale TEXT NOT NULL CHECK (locale IN ('fr', 'en')),
    admin BOOLEAN NOT NULL DEFAULT false,
    -- Sessions and emailed links carry this number. Incrementing it revokes them all.
    auth_version INTEGER NOT NULL DEFAULT 0,
    confirmed_at TIMESTAMPTZ,
    suspended_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (phone_verified_at IS NULL OR phone IS NOT NULL)
);

CREATE UNIQUE INDEX users_email_key ON users (lower(email));
-- One account per verified number. Typed numbers don't count: anyone could block someone else's.
CREATE UNIQUE INDEX users_verified_phone ON users (phone) WHERE phone_verified_at IS NOT NULL;

-- The code each user was last given to send us. A newer one replaces it.
CREATE TABLE phone_verifications (
    user_id UUID PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    code TEXT NOT NULL UNIQUE,
    expires_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE social_logins (
    provider social_provider NOT NULL,
    provider_user_id TEXT NOT NULL CHECK (provider_user_id <> ''),
    user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (provider, provider_user_id)
);

CREATE INDEX social_logins_user ON social_logins (user_id);

CREATE TABLE rate_limits (
    bucket TEXT NOT NULL,
    -- A keyed hash, so that no email or IP address is stored.
    key_hash BYTEA NOT NULL,
    window_start TIMESTAMPTZ NOT NULL,
    hits INTEGER NOT NULL,
    PRIMARY KEY (bucket, key_hash, window_start)
);

CREATE INDEX rate_limits_window_start ON rate_limits (window_start);

-- Settings and places

-- One row. Rates are in basis points: 800 is 8%.
CREATE TABLE settings (
    id BOOLEAN PRIMARY KEY DEFAULT true CHECK (id),
    commission_bps INTEGER NOT NULL DEFAULT 800 CHECK (commission_bps > 0),
    advance_bps INTEGER NOT NULL DEFAULT 8000 CHECK (advance_bps > 0),
    price_tolerance_bps INTEGER NOT NULL DEFAULT 200 CHECK (price_tolerance_bps > 0),
    max_open_requests INTEGER NOT NULL DEFAULT 5 CHECK (max_open_requests > 0),
    request_open_hours INTEGER NOT NULL DEFAULT 168 CHECK (request_open_hours > 0),
    offer_valid_hours INTEGER NOT NULL DEFAULT 24 CHECK (offer_valid_hours > 0),
    order_deadline_hours INTEGER NOT NULL DEFAULT 12 CHECK (order_deadline_hours > 0),
    delivery_code_digits INTEGER NOT NULL DEFAULT 4 CHECK (delivery_code_digits BETWEEN 4 AND 8),
    delivery_code_attempts INTEGER NOT NULL DEFAULT 3 CHECK (delivery_code_attempts > 0),
    delivery_attempts INTEGER NOT NULL DEFAULT 2 CHECK (delivery_attempts > 0),
    -- What is left after the advance always covers the commission.
    CHECK (commission_bps + advance_bps <= 10000)
);

INSERT INTO settings DEFAULT VALUES;

CREATE TABLE currencies (
    code TEXT PRIMARY KEY CHECK (code ~ '^[A-Z]{3}$'),
    -- Digits after the decimal point: 2 for the euro, 0 for the CFA franc.
    decimals SMALLINT NOT NULL CHECK (decimals BETWEEN 0 AND 3),
    -- How many of its units one euro is worth.
    per_euro NUMERIC(18, 6) NOT NULL CHECK (per_euro > 0),
    -- A smaller price difference is not worth a transfer.
    min_difference NUMERIC(18, 3) NOT NULL DEFAULT 0 CHECK (min_difference >= 0),
    CHECK (code <> 'EUR' OR (decimals = 2 AND per_euro = 1))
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

INSERT INTO currencies (code, decimals, per_euro, min_difference) VALUES ('EUR', 2, 1, 1.5), ('XOF', 0, 655.957, 1000);
INSERT INTO countries (code, currency, origin, destination) VALUES ('FR', 'EUR', true, false), ('SN', 'XOF', false, true);
INSERT INTO country_names (country, locale, name)
VALUES ('FR', 'fr', 'France'), ('FR', 'en', 'France'), ('SN', 'fr', 'Sénégal'), ('SN', 'en', 'Senegal');

-- Organisations: carriers and shoppers

CREATE TYPE organisation_kind AS ENUM ('carrier', 'shopper');
-- Fixed, several per person. Code checks the permissions behind them. An associate helps the owner of a shopper organisation.
CREATE TYPE organisation_role AS ENUM ('owner', 'operations', 'finance', 'support', 'pickup_point', 'courier', 'associate');
CREATE TYPE site_kind AS ENUM ('office', 'warehouse', 'hub', 'pickup_point');
CREATE TYPE site_status AS ENUM ('pending', 'active', 'inactive');
CREATE TYPE delivery_mode AS ENUM ('home', 'pickup_point');
CREATE TYPE shopper_status AS ENUM ('pending', 'approved', 'rejected', 'suspended');

CREATE TABLE organisations (
    id UUID PRIMARY KEY,
    kind organisation_kind NOT NULL,
    name TEXT NOT NULL CHECK (name <> ''),
    -- NULL: customers are not offered this carrier.
    activated_at TIMESTAMPTZ,
    -- Shown first to customers.
    preferred BOOLEAN NOT NULL DEFAULT false,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Only carriers are offered to customers.
    CONSTRAINT organisations_active_carrier CHECK (kind = 'carrier' OR (activated_at IS NULL AND NOT preferred))
);

-- Customers tell shoppers apart by name.
CREATE UNIQUE INDEX organisations_shopper_name ON organisations (lower(name)) WHERE kind = 'shopper';

CREATE TABLE memberships (
    organisation_id UUID NOT NULL REFERENCES organisations (id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    roles organisation_role[] NOT NULL CHECK (cardinality(roles) > 0),
    -- Explicit, so that a member whose last site disappears sees none, rather than all.
    all_sites BOOLEAN NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (organisation_id, user_id)
);

CREATE INDEX memberships_user ON memberships (user_id);
CREATE UNIQUE INDEX memberships_one_owner ON memberships (organisation_id) WHERE 'owner' = ANY (roles);

-- Deleted once accepted. Whoever confirmed the address may accept.
CREATE TABLE invitations (
    id UUID PRIMARY KEY,
    organisation_id UUID NOT NULL REFERENCES organisations (id) ON DELETE CASCADE,
    email TEXT NOT NULL CHECK (email <> ''),
    roles organisation_role[] NOT NULL CHECK (cardinality(roles) > 0),
    all_sites BOOLEAN NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX invitations_email ON invitations (organisation_id, lower(email));
CREATE INDEX invitations_by_email ON invitations (lower(email));
CREATE UNIQUE INDEX invitations_one_owner ON invitations (organisation_id) WHERE 'owner' = ANY (roles);

CREATE TABLE sites (
    id UUID PRIMARY KEY,
    -- Pickup points belong to no carrier. See carrier_sites.
    organisation_id UUID REFERENCES organisations (id),
    kind site_kind NOT NULL,
    name TEXT NOT NULL CHECK (name <> ''),
    city_id UUID NOT NULL REFERENCES cities (id),
    address TEXT NOT NULL CHECK (address <> ''),
    landmarks TEXT NOT NULL,
    phone TEXT CHECK (phone ~ '^\+[1-9][0-9]{6,14}$'),
    status site_status NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((organisation_id IS NULL) = (kind = 'pickup_point')),
    CHECK (status <> 'pending' OR kind = 'pickup_point')
);

CREATE INDEX sites_organisation ON sites (organisation_id);
CREATE INDEX sites_city ON sites (city_id);

-- The carriers that use a pickup point.
CREATE TABLE carrier_sites (
    organisation_id UUID NOT NULL REFERENCES organisations (id) ON DELETE CASCADE,
    site_id UUID NOT NULL REFERENCES sites (id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (organisation_id, site_id)
);

CREATE INDEX carrier_sites_site ON carrier_sites (site_id);

CREATE TABLE membership_sites (
    organisation_id UUID NOT NULL,
    user_id UUID NOT NULL,
    site_id UUID NOT NULL REFERENCES sites (id) ON DELETE CASCADE,
    PRIMARY KEY (organisation_id, user_id, site_id),
    FOREIGN KEY (organisation_id, user_id) REFERENCES memberships (organisation_id, user_id) ON DELETE CASCADE
);

CREATE TABLE invitation_sites (
    invitation_id UUID NOT NULL REFERENCES invitations (id) ON DELETE CASCADE,
    site_id UUID NOT NULL REFERENCES sites (id) ON DELETE CASCADE,
    PRIMARY KEY (invitation_id, site_id)
);

-- An organisation that buys for customers. Its first member applied, and owns it.
CREATE TABLE shoppers (
    organisation_id UUID PRIMARY KEY REFERENCES organisations (id) ON DELETE CASCADE,
    status shopper_status NOT NULL,
    -- Where they buy.
    country TEXT NOT NULL REFERENCES countries (code),
    presentation TEXT NOT NULL CHECK (presentation <> ''),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    status_since TIMESTAMPTZ NOT NULL DEFAULT now()
);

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

-- Messages and audit

-- Emails waiting to be sent. A row is deleted once its email is sent or expires.
CREATE TABLE outbox (
    id UUID PRIMARY KEY,
    kind TEXT NOT NULL,
    recipient TEXT NOT NULL,
    subject TEXT NOT NULL,
    body TEXT NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL,
    -- A notification is an email that WhatsApp may replace, when it is sent.
    user_id UUID REFERENCES users (id) ON DELETE CASCADE,
    -- Meta's name for the approved text. Emptied once WhatsApp has failed, which leaves the email.
    template TEXT,
    parameters TEXT[] NOT NULL DEFAULT '{}',
    locale TEXT NOT NULL DEFAULT 'fr',
    -- Set while we wait for Meta to report a delivery.
    whatsapp_message_id TEXT,
    CHECK (template IS NULL OR user_id IS NOT NULL)
);

CREATE INDEX outbox_next_attempt_at_idx ON outbox (next_attempt_at);

-- Who did what, when, and where. Never holds an email address or a phone number.
CREATE TABLE audit_log (
    id UUID PRIMARY KEY,
    actor_id UUID REFERENCES users (id) ON DELETE SET NULL,
    action TEXT NOT NULL,
    organisation_id UUID REFERENCES organisations (id) ON DELETE SET NULL,
    site_id UUID,
    -- What was acted on, of a type that depends on the action.
    subject_id UUID,
    detail TEXT NOT NULL DEFAULT '',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX audit_log_created_at ON audit_log (created_at DESC, id);
CREATE INDEX audit_log_organisation ON audit_log (organisation_id, created_at DESC);

-- Prices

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

-- Marketplace

CREATE TYPE request_status AS ENUM ('open', 'expired', 'cancelled', 'paid', 'confirmed', 'ordered', 'refunded', 'closed');
CREATE TYPE offer_status AS ENUM ('live', 'reserved', 'expired', 'withdrawn', 'accepted', 'closed', 'cancelled');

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
    -- FRSN-7K2M9Q goes from France to Senegal. Then comes the code.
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
    -- What the customer paid for. Refers to offer_options, which comes later.
    accepted_option_id UUID,
    CHECK ((pickup_point_id IS NOT NULL) = (delivery_mode = 'pickup_point')),
    CHECK ((delivery_mode = 'home') = (district IS NOT NULL AND description IS NOT NULL AND landmarks IS NOT NULL AND phone IS NOT NULL)),
    CHECK ((latitude_e6 IS NULL) = (longitude_e6 IS NULL)),
    CHECK ((accepted_option_id IS NOT NULL) = (status NOT IN ('open', 'expired', 'cancelled')))
);

-- The code alone tells requests apart, for whoever mistypes the route.
CREATE UNIQUE INDEX requests_code ON requests (right(reference, 6));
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

CREATE INDEX outbox_whatsapp_message ON outbox (whatsapp_message_id) WHERE whatsapp_message_id IS NOT NULL;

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
    -- The rates of the day, so that a heavier parcel is priced with them.
    rate_card JSONB,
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

ALTER TABLE requests ADD FOREIGN KEY (accepted_option_id) REFERENCES offer_options (id);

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

-- Money

CREATE TYPE payment_provider AS ENUM ('manual', 'stub');
CREATE TYPE payment_status AS ENUM ('started', 'declared', 'accepted', 'refunded', 'cancelled', 'rejected');
CREATE TYPE payout_kind AS ENUM ('advance', 'refund', 'balance');
CREATE TYPE payout_status AS ENUM ('due', 'sent', 'cancelled');
CREATE TYPE ledger_account AS ENUM ('cash', 'customer', 'shopper', 'carrier', 'commission');
CREATE TYPE difference_status AS ENUM ('due', 'paid', 'absorbed', 'cancelled');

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

-- What customers pay.
CREATE TABLE payments (
    id UUID PRIMARY KEY,
    request_id UUID NOT NULL REFERENCES requests (id),
    option_id UUID NOT NULL REFERENCES offer_options (id),
    -- Empty when it pays for the offer.
    difference_id UUID REFERENCES price_differences (id),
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
CREATE UNIQUE INDEX payments_one_accepted ON payments (request_id) WHERE status = 'accepted' AND difference_id IS NULL;
CREATE UNIQUE INDEX payments_one_accepted_difference ON payments (difference_id) WHERE status = 'accepted';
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
    -- Whom an advance or a balance is for.
    shopper_id UUID REFERENCES organisations (id),
    amount NUMERIC(18, 3) NOT NULL CHECK (amount > 0),
    currency TEXT NOT NULL REFERENCES currencies (code),
    euros NUMERIC(12, 2) NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    sent_at TIMESTAMPTZ,
    sent_by UUID REFERENCES users (id) ON DELETE SET NULL,
    reference TEXT CHECK (reference <> ''),
    CHECK ((kind = 'refund') = (payment_id IS NOT NULL)),
    CHECK ((kind = 'refund') = (shopper_id IS NULL)),
    CHECK ((status = 'sent') = (sent_at IS NOT NULL AND reference IS NOT NULL))
);

CREATE UNIQUE INDEX payouts_one_advance ON payouts (request_id) WHERE kind = 'advance';
CREATE UNIQUE INDEX payouts_one_balance ON payouts (request_id) WHERE kind = 'balance';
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

-- Transport and delivery

CREATE TYPE transport_source AS ENUM ('sapotea', 'direct');
CREATE TYPE parcel_status AS ENUM ('created', 'awaiting_reception', 'delivered_to_warehouse', 'received');
CREATE TYPE problem_kind AS ENUM ('wrong_item', 'damaged', 'lost');
CREATE TYPE problem_outcome AS ENUM ('checked', 'replaced', 'delivered_anyway', 'refunded');
CREATE TYPE tracking_provider AS ENUM ('trackingmore', 'stub');
CREATE TYPE inbound_status AS ENUM ('waiting', 'moving', 'delivered', 'problem');
CREATE TYPE expedition_status AS ENUM ('planned', 'departed', 'arrived');
CREATE TYPE shipping_status AS ENUM ('packing', 'shipped', 'arrived', 'delivering', 'ready', 'delivered');
CREATE TYPE attempt_reason AS ENUM ('absent', 'unreachable', 'wrong_address');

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

-- A parcel that the carrier receives.
CREATE TABLE items (
    id UUID PRIMARY KEY,
    transport_order_id UUID NOT NULL REFERENCES transport_orders (id),
    status parcel_status NOT NULL,
    status_since TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Its box, once it joins an expedition.
    container_id UUID REFERENCES containers (id),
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
    closed_at TIMESTAMPTZ,
    -- How it ended, for statistics.
    outcome problem_outcome,
    CHECK (outcome IS NULL OR closed_at IS NOT NULL)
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

-- Why a parcel can't go on, if anything.
CREATE VIEW holds AS
SELECT t.request_id,
       CASE WHEN EXISTS (SELECT 1 FROM items i JOIN problems p ON p.item_id = i.id AND p.closed_at IS NULL WHERE i.transport_order_id = t.id) THEN 'problem'
            WHEN EXISTS (SELECT 1 FROM price_differences d WHERE d.request_id = t.request_id AND d.status = 'due') THEN 'difference'
            WHEN EXISTS (SELECT 1 FROM shippings s WHERE s.transport_order_id = t.id AND s.held_at IS NOT NULL) THEN 'attempts'
       END AS hold
FROM transport_orders t
WHERE t.request_id IS NOT NULL;

-- What an admin may have to look into, at most one line for each request.
CREATE VIEW flagged_requests AS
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
