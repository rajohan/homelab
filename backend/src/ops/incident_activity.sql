-- Each transition belongs to one rolling hour in [now - 24h, now).
-- A long incident can close during the window without opening in it.
WITH transitions AS (
    SELECT started_at AS at, true AS opened
    FROM operational_incidents
    WHERE started_at >= now() - interval '24 hours' AND started_at < now()
    UNION ALL
    SELECT resolved_at, false
    FROM operational_incidents
    WHERE state = 'resolved'
      AND resolved_at >= now() - interval '24 hours' AND resolved_at < now()
), hourly AS (
    SELECT floor(extract(epoch FROM (at - (now() - interval '24 hours'))) / 3600)::int AS bucket,
           count(*) FILTER (WHERE opened) AS opened,
           count(*) FILTER (WHERE NOT opened) AS resolved
    FROM transitions
    GROUP BY bucket
)
SELECT jsonb_build_object(
    'start', now() - (24 - bucket) * interval '1 hour',
    'opened', coalesce(opened, 0),
    'resolved', coalesce(resolved, 0)
)
FROM generate_series(0, 23) AS hours(bucket)
LEFT JOIN hourly USING (bucket)
ORDER BY bucket
