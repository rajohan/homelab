-- The existing proposal index also covers successful tools with pending job IDs.
-- Only aggregate outcomes leave Jobs. Never pass application output to a model.
SELECT t.id, t.run_id, (t.state='approved') AS approved, r.owner, r.task_id, t.proposal->'follow' AS follow,
       evidence.results, clock_timestamp() >= t.finished_at + interval '24 hours' AS expired
FROM mira_tool_receipts t
JOIN mira_runs r ON r.id=t.run_id
JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
CROSS JOIN LATERAL (
    SELECT jsonb_agg(jsonb_build_object(
        'state', CASE WHEN pending.controller THEN control.value->>'phase' ELSE j.state END,
        'batch', batch.value->>'phase',
        'action', j.action,
        'items', CASE WHEN jsonb_typeof(j.payload->'items')='array'
                      THEN jsonb_array_length(j.payload->'items') END,
        'proof', CASE WHEN j.state='succeeded' THEN j.results END
    )) AS results,
    bool_or(j.state IN ('queued','running') OR batch.value->>'phase' IN ('waiting','running')
            OR control.value->>'phase' IN ('waiting','submitted')) AS busy
    FROM (
        SELECT id::uuid, (t.proposal#>>'{follow,controller}')::boolean AS controller,
            CASE WHEN t.state='approved' THEN 'human:'||r.owner
                ELSE 'automation:'||(t.proposal#>>'{follow,account}') END AS actor
        FROM jsonb_array_elements_text(t.proposal#>'{follow,ids}') ids(id)
    ) pending
    LEFT JOIN job_runs j ON NOT pending.controller AND j.id=pending.id AND j.requested_by=pending.actor
    LEFT JOIN operation_snapshots batch ON batch.key='maintenance.batch:'||j.id::text
    LEFT JOIN operation_snapshots control ON pending.controller
        AND control.key='maintenance.proxmox.run:'||pending.id::text AND control.value->>'actor'=pending.actor
) evidence
WHERE t.proposal IS NOT NULL AND t.proposal ? 'follow'
  AND (t.state='succeeded' OR (t.state='approved' AND t.tool IN ('mira_service_restart_propose','mira_backup_propose','mira_dashboard_request')))
  AND r.manual AND r.automation_id IS NULL AND NOT r.cancel_requested AND r.approval_revoked_at IS NULL
  AND c.archived_at IS NULL AND c.deleted_at IS NULL
  AND (evidence.busy IS NOT TRUE OR clock_timestamp() >= t.finished_at + interval '24 hours')
ORDER BY t.finished_at,t.id LIMIT 16 FOR UPDATE OF t SKIP LOCKED
