-- Only retained incidents for the same rule, host and service count together.
WITH episodes AS (
 SELECT name,host,service,id,state,started_at,
    count(*) OVER group_key AS occurrences,
    min(started_at) OVER group_key AS first,
    row_number() OVER (PARTITION BY name,host,service ORDER BY started_at DESC,id DESC) AS priority
 FROM operational_incidents
 WHERE started_at>=now()-interval '30 days'
 WINDOW group_key AS (PARTITION BY name,host,service)
)
SELECT to_jsonb(r) FROM (
 SELECT name,host,service,id,state,started_at AS latest,first,occurrences
 FROM episodes WHERE occurrences>=2 AND priority=1
 ORDER BY occurrences DESC,started_at DESC,id DESC LIMIT 16
) r
