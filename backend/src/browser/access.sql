-- Both reads and mutations evaluate the same account switches, live run lease and profile grant.
SELECT g.id, g.conversation_id, g.run_id, g.run_lease, g.mode, g.state, g.slept, g.retained,
       (r.manual AND r.task_id IS NULL AND r.automation_id IS NULL) IS TRUE AS manual_chat,
       CASE WHEN k.controller='mira' AND g.mode='control' AND r.manual AND r.task_id IS NULL AND r.automation_id IS NULL
              AND g.policy->'pageInput' @> jsonb_build_object('epoch',k.epoch,'run',r.id,'lease',r.lease_token)
            THEN g.policy#>'{pageInput,protected}' END AS protected_origins,
       g.policy - 'delegated' - 'pageInput' AS policy, g.expires_at, g.download_origin,
       floor(extract(epoch FROM least(g.expires_at, CASE WHEN r.state='running' THEN r.lease_expires_at END,
             CASE WHEN r.state='running' AND r.budget_seconds>0 THEN r.started_at+r.budget_seconds*interval '1 second' END) - clock_timestamp())*1000)::bigint AS lease_millis,
       coalesce(k.controller,'mira') AS controller, k.epoch, g.profile_id,
       CASE WHEN p.id IS NULL THEN NULL WHEN p.desktop_connection_id IS NULL THEN 'server' ELSE 'windows' END AS placement,
       (g.state IN ('pending','active') AND (g.expires_at IS NULL OR g.expires_at>clock_timestamp())
        AND (NOT (g.policy ? 'connected') OR (g.policy->>'networkVersion'='2' AND r.automation_id IS NULL AND $2))
        AND (g.run_id IS NULL OR (r.manual AND NOT r.cancel_requested))
        AND ((r.state='running' AND r.lease_token=g.run_lease AND r.lease_expires_at>clock_timestamp()
              AND (r.budget_seconds=0 OR r.started_at+r.budget_seconds*interval '1 second'>clock_timestamp()))
             OR (g.retained AND (r.id IS NULL OR r.state='completed') AND k.controller='human'
                 AND r.automation_id IS NULL AND r.task_id IS NULL AND (r.id IS NULL OR p.id IS NOT NULL)))
        AND c.deleted_at IS NULL AND c.archived_at IS NULL AND coalesce(u.enabled,true) AND b.enabled
        AND (r.automation_id IS NULL OR (a.deleted_at IS NULL AND s.enabled
             AND (a.schedule->>'event' IS DISTINCT FROM 'agentmail' OR i.enabled)))
        AND (NOT (g.policy ? 'delegated') OR (r.automation_id IS NULL AND r.task_id IS NULL))
        AND g.controls=jsonb_build_array(coalesce(u.version,1),b.version,a.version,s.version,
             CASE WHEN a.schedule->>'event'='agentmail' THEN i.version END)) IS TRUE AS available
FROM mira_browser_access g
JOIN mira_conversations c ON c.id=g.conversation_id AND c.owner=g.owner
LEFT JOIN mira_runs r ON r.id=g.run_id AND r.owner=g.owner AND r.conversation_id=c.id
LEFT JOIN mira_browser_consoles k ON k.access_id=g.id
LEFT JOIN mira_browser_processes p ON p.access_id=g.id AND p.state='active' AND p.phase='created'
                                 AND p.lease_expires_at>clock_timestamp()
LEFT JOIN mira_switches u ON u.owner=g.owner AND u.key='autonomy'
LEFT JOIN mira_switches b ON b.owner=g.owner AND b.key='computer:browser'
LEFT JOIN mira_automations a ON a.id=r.automation_id AND a.owner=r.owner
LEFT JOIN mira_switches s ON s.owner=g.owner AND s.key='automation:'||a.id::text
LEFT JOIN mira_switches i ON i.owner=g.owner AND i.key='integration:agentmail'
WHERE g.owner=$1
  AND ($3::uuid IS NULL OR g.id=$3)
  AND ($4::uuid IS NULL OR (c.id=$4 AND g.state<>'closed' AND c.archived_at IS NULL AND c.deleted_at IS NULL))
  AND ($5::uuid IS NULL OR r.id=$5)
ORDER BY g.created_at DESC,g.id DESC LIMIT 50
