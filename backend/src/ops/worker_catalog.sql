WITH live_catalogs AS (
    SELECT w.started_at, w.id, s.value
    FROM workers w
    JOIN operation_snapshots s ON s.key = 'worker.catalog:' || w.id::text
    WHERE NOT w.draining AND w.heartbeat_at > now() - interval '30 seconds'
), catalogs AS (
    SELECT started_at, id, value FROM live_catalogs
    UNION ALL
    SELECT captured_at, NULL::uuid, value FROM operation_snapshots
    WHERE key = 'worker.catalog' AND NOT EXISTS (SELECT FROM live_catalogs)
)
