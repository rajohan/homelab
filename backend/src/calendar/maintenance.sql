-- Use the same half-open window and host-specific service list for history and dispatch.
-- Only an explicit "all" matches an incident with no service label.
SELECT w.id AS window_id, w.starts_at, w.ends_at, w.title, i.id AS incident,
       i.name, i.host, i.service, i.started_at, i.state, i.severity, i.observed_at,
       (i.severity IN ('info','warning') AND (w.maintenance->'deferRules') ? i.name) IS TRUE AS eligible
FROM mira_calendar_events w
JOIN operational_incidents i ON i.started_at>=w.starts_at AND i.started_at<w.ends_at
   AND EXISTS (
       SELECT 1 FROM jsonb_array_elements(w.maintenance->'targets') AS t(target)
       WHERE i.host=t.target->>'host'
         AND (t.target->>'services'='all' OR (t.target->'services'->'only') ? i.service)
   )
WHERE w.owner=$1 AND w.maintenance IS NOT NULL
