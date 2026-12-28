-- The value stays: too much depends on the type to replace it, and the previous version never writes it.
UPDATE requests SET status = 'ordered' WHERE status = 'closed';
DELETE FROM request_events WHERE status = 'closed';
