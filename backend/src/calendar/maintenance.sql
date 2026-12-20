-- One scoped interval for incident history, calendar review and dispatch.
-- A missing host, an earlier occurrence or a different service cannot match.
SELECT w.id AS window_id, w.starts_at, w.ends_at, w.title, i.id AS incident,
       i.name, i.started_at, i.state, i.severity, i.observed_at,
       (i.severity IN ('info','warning') AND i.name=w.maintenance->>'deferRule') IS TRUE AS eligible
FROM mira_calendar_events w
JOIN operational_incidents i ON i.host=w.maintenance->>'host'
   AND (w.maintenance->>'service' IS NULL OR i.service=w.maintenance->>'service')
   AND i.started_at>=w.starts_at AND i.started_at<w.ends_at
WHERE w.owner=$1 AND w.maintenance IS NOT NULL
