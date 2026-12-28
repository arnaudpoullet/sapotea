-- The check on the accepted option stays: it allows all that the old one did, and requests may be closed by now.
DROP VIEW holds;
CREATE OR REPLACE VIEW flagged_requests AS
SELECT t.request_id,
       CASE WHEN bool_or(p.id IS NOT NULL) THEN 'problem' WHEN bool_or(i.status = 'created') THEN 'untracked' ELSE 'suspended_customer' END AS flag
FROM transport_orders t
JOIN items i ON i.transport_order_id = t.id
LEFT JOIN problems p ON p.item_id = i.id AND p.closed_at IS NULL
WHERE t.request_id IS NOT NULL
  AND (p.id IS NOT NULL OR i.status = 'created' OR EXISTS (
      SELECT 1 FROM price_differences d JOIN requests r ON r.id = d.request_id JOIN users u ON u.id = r.customer_id
      WHERE d.request_id = t.request_id AND d.status = 'due' AND u.suspended_at IS NOT NULL))
GROUP BY t.request_id;
DROP TABLE carrier_payments, code_attempts, delivery_attempts, shipping_events;
ALTER TABLE items DROP COLUMN container_id;
ALTER TABLE problems DROP COLUMN outcome;
DROP TYPE problem_outcome;
DROP TABLE containers, shippings, expeditions;
DROP TYPE attempt_reason, shipping_status, expedition_status;
