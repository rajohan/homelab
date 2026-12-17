INSERT INTO mira_event_deliveries(event_id, automation_id, next_attempt_at)
SELECT $3, a.id, $5
FROM mira_automations a
JOIN mira_switches grant_switch ON grant_switch.owner = a.owner
    AND grant_switch.key = 'automation:' || a.id::text AND grant_switch.enabled
WHERE a.owner = $1 AND a.deleted_at IS NULL
  AND ($6::uuid IS NULL OR a.id=$6)
    AND a.schedule->>'kind' = 'event' AND a.schedule->>'event' = $2
    AND ($2 <> 'agentmail' OR EXISTS (
        SELECT FROM mira_switches WHERE owner = $1 AND key = 'integration:agentmail' AND enabled
    ))
    AND NOT EXISTS (
        SELECT FROM mira_switches s
        WHERE s.owner = $1 AND (
            s.key IN ('autonomy', grant_switch.key)
            OR ($2 = 'agentmail' AND s.key = 'integration:agentmail')
        ) AND (
            NOT s.enabled
            OR (s.key = 'integration:agentmail' AND s.binding_activated_at > $4)
            OR (NOT EXISTS (
                SELECT FROM mira_control_windows w WHERE w.owner = s.owner AND w.key = s.key
                    AND w.started_at <= $4 AND (w.ended_at IS NULL OR w.ended_at > $4)
            ) AND (s.changed_at > $4 OR EXISTS (
                SELECT FROM mira_control_windows w WHERE w.owner = s.owner AND w.key = s.key
            )))
        )
    )
    AND NOT EXISTS (
        SELECT FROM mira_event_deliveries d WHERE d.event_id = $3 AND d.automation_id = a.id
    )
ORDER BY a.id
LIMIT CASE WHEN $2 = 'agentmail' THEN
    greatest(0, 10 - (SELECT count(*) FROM mira_event_deliveries WHERE event_id = $3))
END
ON CONFLICT DO NOTHING
