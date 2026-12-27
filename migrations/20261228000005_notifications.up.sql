-- A notification is an email that WhatsApp may replace, when it is sent.
ALTER TABLE outbox
    ADD COLUMN user_id UUID REFERENCES users (id) ON DELETE CASCADE,
    -- Meta's name for the approved text. Emptied once WhatsApp has failed, which leaves the email.
    ADD COLUMN template TEXT,
    ADD COLUMN parameters TEXT[] NOT NULL DEFAULT '{}',
    ADD COLUMN locale TEXT NOT NULL DEFAULT 'fr',
    -- Set while we wait for Meta to report a delivery.
    ADD COLUMN whatsapp_message_id TEXT,
    ADD CHECK (template IS NULL OR user_id IS NOT NULL);

CREATE INDEX outbox_whatsapp_message ON outbox (whatsapp_message_id) WHERE whatsapp_message_id IS NOT NULL;
