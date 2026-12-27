-- One row. Rates are in basis points: 800 is 8%.
CREATE TABLE settings (
    id BOOLEAN PRIMARY KEY DEFAULT true CHECK (id),
    commission_bps INTEGER NOT NULL DEFAULT 800 CHECK (commission_bps > 0),
    advance_bps INTEGER NOT NULL DEFAULT 8000 CHECK (advance_bps > 0),
    price_tolerance_bps INTEGER NOT NULL DEFAULT 200 CHECK (price_tolerance_bps > 0),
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
