-- A shared automation account can serve more than one operator. A matching
-- principal alone is insufficient. Require the original owner's tool receipt.
SELECT DISTINCT ON (j.id) j.id, t.id AS receipt,
    CASE WHEN r.settings->>'agent' IS NULL THEN 'Mira' ELSE coalesce(agent.name, 'Specialist') END
FROM mira_tool_receipts t
JOIN mira_runs r ON r.id=t.run_id
JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
LEFT JOIN mira_agents agent ON agent.owner=r.owner AND agent.id::text=r.settings->>'agent'
CROSS JOIN LATERAL jsonb_array_elements_text(coalesce(
    t.proposal#>'{follow,ids}',t.proposal#>'{jobs,ids}')) ids(job)
JOIN job_runs j ON j.id=ids.job::uuid
    AND j.requested_by='automation:'||coalesce(t.proposal#>>'{follow,account}',t.proposal#>>'{jobs,account}')
LEFT JOIN mira_dashboard_profiles profile ON profile.owner=r.owner
LEFT JOIN automation_accounts a ON profile.owner IS NULL
    AND a.id=coalesce(t.proposal#>>'{follow,account}',t.proposal#>>'{jobs,account}')::uuid
    AND a.disabled_at IS NULL AND a.capabilities ? 'jobs:read'
WHERE (
    (a.id IS NOT NULL AND (t.proposal ? 'jobs' OR EXISTS (
        SELECT FROM automation_credentials cred
        WHERE cred.account_id=a.id AND cred.id=(t.proposal#>>'{follow,credential}')::uuid
        AND cred.revoked_at IS NULL AND (cred.expires_at IS NULL OR cred.expires_at>now())
    ))) OR
    (profile.enabled AND profile.capabilities ? 'jobs:read'
        AND profile.id=coalesce(t.proposal#>>'{follow,account}',t.proposal#>>'{jobs,account}')::uuid
        AND (t.proposal ? 'jobs' OR profile.generation=(t.proposal#>>'{follow,credential}')::uuid))
) AND t.proposal IS NOT NULL AND t.state='succeeded' AND r.owner=$1
    AND r.manual AND NOT r.cancel_requested AND r.automation_id IS NULL AND r.approval_revoked_at IS NULL
    AND c.archived_at IS NULL AND c.deleted_at IS NULL
    AND (j.state IN ('queued','running') OR j.finished_at>=now()-interval '15 minutes'
        OR EXISTS (SELECT FROM operation_snapshots s WHERE s.key='maintenance.batch:'||j.id::text
            AND (s.value->>'phase' IN ('waiting','running') OR s.captured_at>=now()-interval '15 minutes'
                 OR j.id=$2)))
ORDER BY j.id,t.created_at DESC
