CREATE OR REPLACE VIEW flagged_requests AS
SELECT t.request_id, CASE WHEN bool_or(p.id IS NOT NULL) THEN 'problem' ELSE 'untracked' END AS flag
FROM transport_orders t
JOIN items i ON i.transport_order_id = t.id
LEFT JOIN problems p ON p.item_id = i.id AND p.closed_at IS NULL
WHERE t.request_id IS NOT NULL AND (p.id IS NOT NULL OR i.status = 'created')
GROUP BY t.request_id;
