-- Shared by activity, the latest chat turn and run details. Keep the tool
-- submission separate from its eventual job outcome. Never return the proposal.
WITH receipts AS NOT MATERIALIZED (
    SELECT r.conversation_id,t.id,t.run_id,t.tool,t.state,t.message,t.created_at,t.finished_at,
        t.file_change->>'path' AS file_path,t.command_record-ARRAY['stdout','stderr','log','sources'] AS command,
        CASE WHEN t.tool IN ('mira_service_restart_propose','mira_backup_propose') AND t.state='approved' AND t.proposal->>'state'='queued'
            THEN jsonb_build_object('channel',t.proposal->'channel','jobId',t.proposal->'jobId') END AS maintenance_receipt,
        CASE WHEN t.proposal ? 'follow' THEN
            CASE WHEN NOT r.cancel_requested AND r.approval_revoked_at IS NULL AND c.archived_at IS NULL
                THEN 'waiting' ELSE 'unavailable' END
            ELSE t.proposal->>'jobStatus' END AS job_status
    FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id
    JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner AND c.deleted_at IS NULL
    WHERE r.owner=$1
)
