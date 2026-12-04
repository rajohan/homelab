SELECT to_jsonb(i) FROM (
WITH reports AS (
        SELECT substring(o.key FROM 9) AS source, o.value->>'capturedAt' AS captured,
            o.captured_at < now()-interval '26 hours' OR o.value->>'complete' IS DISTINCT FROM 'true' AS stale,
            CASE WHEN r.value->>'capturedAt'=o.value->>'capturedAt' AND r.captured_at>now()-interval '26 hours'
                THEN r.value ELSE o.value END AS inventory
        FROM operation_snapshots o LEFT JOIN operation_snapshots r ON r.key='updates.resolved:'||substring(o.key FROM 9)
        WHERE o.key LIKE 'updates:%'
    )
    SELECT source, captured AS "capturedAt", stale, item->>'name' AS container,
        item->>'image' AS image, coalesce(item->>'installedVersion',
            substring(split_part(item->>'image','@',1) FROM ':v?([0-9]+[.][0-9]+[.][0-9]+(?:[-+][0-9A-Za-z.+-]+)?)$')) AS version
    FROM reports JOIN operation_snapshots release ON release.key='homelab.release'
    CROSS JOIN LATERAL jsonb_array_elements(CASE WHEN jsonb_typeof(inventory->'items')='array'
        THEN inventory->'items' ELSE '[]'::jsonb END) item
    WHERE item->>'kind'='container' AND starts_with(lower(item->>'image'), 'ghcr.io/'||lower(release.value->>'repository')||'/')
    ORDER BY source, container LIMIT 101
) i
