-- A batch generates a fresh controller ID for each dispatch. Only that step
-- proves ownership. Direct requests need their receipts for replay checks.
WITH expired AS (
    SELECT key, value FROM operation_snapshots
    WHERE starts_with(key, 'maintenance.batch:')
      AND value->>'phase' IN ('complete', 'attention')
      AND captured_at < now() - make_interval(days => $1)
    LIMIT $2 FOR UPDATE
), children AS (
    DELETE FROM operation_snapshots c
    USING expired b, jsonb_array_elements(b.value->'steps') step
    WHERE step->>'channel' = 'controller'
      AND c.key = 'maintenance.proxmox.run:' || (step->>'child')
      AND c.value->>'id' = step->>'child'
      AND c.value->>'actor' = b.value->>'actor'
      AND (c.value->>'phase', step->>'state') IN (('verified', 'done'), ('refused', 'failed'))
      AND c.captured_at < now() - make_interval(days => $1)
      AND NOT EXISTS (SELECT FROM operation_snapshots a
          WHERE a.key = 'maintenance.proxmox.active' AND a.value->>'id' = step->>'child')
      AND NOT EXISTS (SELECT FROM mira_tool_receipts t WHERE t.id = (step->>'child')::uuid)
)
-- The worker counts parent rows to decide whether to drain another page.
DELETE FROM operation_snapshots WHERE key IN (SELECT key FROM expired)
