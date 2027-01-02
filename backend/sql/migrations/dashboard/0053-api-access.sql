-- Keep the effective deletion rights of existing clients. A stale editor must
-- reload its selection before it can remove one of the newly visible grants.
WITH permissions AS (
    SELECT a.id, jsonb_agg(scope || ':delete' ORDER BY scope) AS extra
    FROM automation_accounts a
    CROSS JOIN unnest(ARRAY['calendar','tasks','mira:memory','mira:reports','mira:conversations']) s(scope)
    WHERE a.capabilities ? (scope || ':write')
      AND NOT a.capabilities ? (scope || ':delete')
    GROUP BY a.id
)
UPDATE automation_accounts a
SET capabilities = a.capabilities || p.extra, version = a.version + 1
FROM permissions p WHERE p.id = a.id;

-- Bounded, content-free metadata. A successful credential check alone must
-- not displace the last call, including when a worker renews its heartbeat.
ALTER TABLE automation_credentials ADD COLUMN last_action jsonb;

-- Old Knowledge edits used the Memory stream. Preserve its positions and the
-- original audit trail, but do not replay page identifiers to Memory clients.
UPDATE homelab_domain_events e
SET kind = 'memory.refresh', subject = 'memory'
WHERE e.stream = 'memory' AND e.kind IN ('memory.updated','memory.created')
  AND NOT EXISTS (
      SELECT FROM mira_memory m
      WHERE m.owner = e.owner AND m.id::text = e.subject AND m.knowledge IS NULL
  );
