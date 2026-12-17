SELECT
    $3 AND EXISTS (
        SELECT FROM mira_runs r JOIN mira_tool_receipts t ON t.run_id=r.id
        JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
        JOIN mira_tasks task ON task.id=r.task_id AND task.conversation_id=c.id AND task.owner=r.owner
        WHERE r.owner=$1 AND r.task_id=$2 AND r.manual AND r.automation_id IS NULL
        AND NOT r.cancel_requested AND r.approval_revoked_at IS NULL
        AND c.deleted_at IS NULL AND c.archived_at IS NULL
        AND ((t.state IN ('approved','succeeded') AND t.proposal ? 'follow')
            OR (t.tool IN ('mira_service_restart_propose','mira_backup_propose','mira_mail_organize_propose') AND t.state='awaiting_approval'
                AND t.created_at>clock_timestamp()-interval '24 hours'))) AS job,
    EXISTS (
        SELECT FROM mira_tasks t
        JOIN mira_runs r ON r.conversation_id=t.conversation_id AND r.owner=t.owner
        JOIN mira_conversations child ON child.parent_run_id=r.id AND child.owner=r.owner
        WHERE t.owner=$1 AND t.id=$2 AND NOT r.cancel_requested AND r.approval_revoked_at IS NULL
            AND (t.work_stopped_at IS NULL OR t.work_stopped_at<r.created_at)
            AND r.state IN ('running','completed','failed','needs_attention')
            AND child.reported_at IS NULL AND child.archived_at IS NULL AND child.deleted_at IS NULL)
    OR EXISTS (
        SELECT FROM mira_tasks t JOIN mira_addressees a ON a.owner=t.owner AND a.conversation_id=t.conversation_id
        WHERE t.owner=$1 AND t.id=$2 AND a.state='pending') AS answers,
    EXISTS (
        SELECT FROM mira_runs r WHERE r.owner=$1 AND r.task_id=$2
        AND r.manual AND r.automation_id IS NULL AND r.state IN ('queued','running')
        AND EXISTS (SELECT FROM mira_audit a WHERE a.owner=r.owner AND a.target=r.task_id::text
            AND ((a.actor='human:'||r.owner AND a.action IN ('task.updated','task.progress_added','task.progress_edited','task.progress_deleted'))
                OR (a.actor LIKE 'mira:%' AND a.actor<>'mira:'||r.id::text AND a.created_at>=r.started_at
                    AND a.action IN ('task.progress_edited','task.progress_deleted')))
            AND (r.task_change_id IS NULL OR a.id>r.task_change_id)))
    OR EXISTS (
        SELECT FROM mira_chat_inputs i JOIN mira_runs r ON r.id=i.run_id
        WHERE r.owner=$1 AND r.task_id=$2 AND i.owner=r.owner
        AND i.conversation_id=r.conversation_id AND i.state IN ('pending','sending')) AS feedback
