-- Require every host and each of its exact services in the same fresh snapshot.
WITH inventory AS (
  SELECT value FROM operation_snapshots
  WHERE key='infrastructure.inventory'
    AND captured_at BETWEEN clock_timestamp()-interval '3 minutes' AND clock_timestamp()
), resources AS (
  SELECT host->>'host' AS host, NULL AS name
  FROM inventory, jsonb_array_elements(value->'hosts') AS host
  UNION ALL
  SELECT item->>'host', item->>'name'
  FROM inventory, jsonb_array_elements(coalesce(value->'applications','[]') || coalesce(value->'services','[]')) AS item
  WHERE item->>'kind' IS DISTINCT FROM 'probe'
)
SELECT NOT EXISTS (
  SELECT FROM jsonb_array_elements($1::jsonb) AS target
  WHERE NOT EXISTS (SELECT FROM resources r WHERE r.host=target->>'host')
     OR EXISTS (
       SELECT FROM jsonb_array_elements_text(target#>'{services,only}') AS service(name)
       WHERE NOT EXISTS (SELECT FROM resources r WHERE r.host=target->>'host' AND r.name=service.name)
     )
)
