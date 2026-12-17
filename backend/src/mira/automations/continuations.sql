WITH edits AS (
    -- Keep deletion separate until the run window has been checked. A
    -- deletion can correct a running turn, but cannot resume idle work.
    SELECT DISTINCT ON (a.owner,a.target,a.action) a.id,a.owner,a.target,a.action,a.created_at,
        CASE WHEN a.action LIKE 'task.progress_%' THEN 'progress' ELSE a.action END AS topic
    FROM mira_audit a
    WHERE a.actor='human:'||a.owner
        AND a.action IN ('task.auto_start_requested','task.resume_requested','task.updated','task.progress_added','task.progress_edited','task.progress_deleted')
        AND a.created_at>($1::timestamptz - interval '24 hours') AND a.created_at<($1::timestamptz + interval '1 millisecond')
        -- An edit replaces only its own previous revision. A removed comment
    -- must never wake the task or hide a different, still pending note.
    AND (a.action NOT IN ('task.progress_added','task.progress_edited') OR EXISTS (
        SELECT FROM mira_progress p WHERE p.revision=a.id AND p.actor=a.actor AND p.task_id::text=a.target))
    ORDER BY a.owner,a.target,a.action,a.id DESC
), task_requests AS (
SELECT DISTINCT ON (a.owner,a.target,a.topic) a.id,a.owner,t.id AS task_id,t.task_number AS task_number,r.id AS run_id,t.conversation_id AS conversation_id,a.action,
    NULL::uuid AS original_message,false AS inherit_auto
FROM edits a JOIN mira_tasks t ON t.id::text=a.target AND t.owner=a.owner
LEFT JOIN LATERAL (
    SELECT * FROM mira_runs WHERE owner=t.owner AND task_id=t.id AND manual
        AND automation_id IS NULL AND conversation_id=t.conversation_id
    ORDER BY id DESC LIMIT 1
) r ON true
LEFT JOIN mira_conversations c ON c.id=t.conversation_id AND c.owner=t.owner
WHERE t.deleted_at IS NULL AND t.assignee='mira' AND t.status NOT IN ('blocked','done')
    AND (t.conversation_id IS NULL OR (c.id IS NOT NULL AND c.parent_run_id IS NULL AND c.deleted_at IS NULL AND c.archived_at IS NULL))
    AND ((a.action='task.auto_start_requested' AND t.auto_start
        AND (t.work_stopped_at IS NULL OR t.work_stopped_at<=a.created_at)
        AND NOT EXISTS (SELECT 1 FROM mira_audit requested WHERE requested.owner=t.owner AND requested.target=t.id::text
            AND requested.actor='human:'||requested.owner AND requested.action='task.run_requested' AND requested.created_at>=a.created_at)
        AND NOT EXISTS (SELECT 1 FROM mira_runs newer WHERE newer.owner=t.owner AND newer.task_id=t.id AND newer.manual AND newer.created_at>a.created_at))
    OR (a.action<>'task.auto_start_requested' AND r.created_at<=a.created_at
    -- Reopening or reassigning a task cannot revive a request from before the last stop.
    AND (t.work_stopped_at IS NULL OR a.created_at>t.work_stopped_at)
    AND EXISTS (SELECT 1 FROM mira_audit started WHERE started.owner=t.owner AND started.target=t.id::text
        AND ((started.actor='human:'||started.owner AND started.action='task.run_requested') OR (started.actor='mira:scheduler' AND started.action='task.auto_started')) AND started.created_at<=a.created_at)
    AND ((a.action='task.resume_requested' AND t.status='in_progress')
        OR (a.action IN ('task.progress_added','task.progress_edited') AND r.state IN ('needs_attention','failed','interrupted')
            AND t.status='in_progress' AND a.created_at>r.finished_at)
        OR (r.state='completed' AND (r.task_change_id IS NULL OR a.id>r.task_change_id)
            AND a.created_at>=r.started_at
            AND (a.created_at<=r.finished_at OR (a.action IN ('task.progress_added','task.progress_edited') AND t.status='in_progress'))
            AND (t.work_stopped_at IS NULL OR t.work_stopped_at<r.created_at)))))
    AND NOT EXISTS (SELECT 1 FROM mira_runs used WHERE used.request_key=a.owner||':'||a.id::text)
    AND NOT EXISTS (SELECT 1 FROM mira_chat_inputs i WHERE i.owner=a.owner AND i.conversation_id=t.conversation_id
        AND i.state IN ('pending','sending') AND i.id<a.id)
    AND NOT EXISTS (SELECT 1 FROM mira_audit stopped WHERE stopped.owner=a.owner
        AND stopped.target=r.id::text AND stopped.action='run.cancel_requested' AND stopped.created_at>=a.created_at)
ORDER BY a.owner,a.target,a.topic,a.id DESC
), candidates AS (
SELECT * FROM task_requests WHERE $2::uuid IS NULL OR id=$2
UNION ALL
SELECT e.id,r.owner,r.task_id,t.task_number,r.id,r.conversation_id,e.action,r.user_message_id,r.task_auto_started
FROM mira_runs r JOIN mira_audit e ON e.id=r.assistant_message_id AND e.owner=r.owner AND e.target=r.id::text
JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
JOIN mira_messages m ON m.id=r.user_message_id AND m.conversation_id=c.id AND m.role='user' AND m.state='completed'
LEFT JOIN mira_tasks t ON t.id=r.task_id AND t.owner=r.owner
WHERE e.actor='mira:executor' AND ((e.action='run.check_pending' AND r.state='completed'
        -- Deliver all results from this turn once. A draft can be approved after the
        -- turn ends, and a fast check can finish before the turn records its reply.
        AND (EXISTS (
            SELECT 1 FROM mira_code_jobs j JOIN mira_tool_receipts receipt ON receipt.id=j.source_receipt_id AND receipt.run_id=r.id
            WHERE j.owner=r.owner AND j.conversation_id=r.conversation_id AND j.task_id=r.task_id
            HAVING bool_and(j.state IN ('completed','failed','cancelled','needs_attention'))
                AND bool_or(j.state IN ('completed','failed','needs_attention'))
                AND greatest(e.created_at,max(j.updated_at)) >= $1::timestamptz-interval '24 hours'
        ) OR (
            EXISTS (SELECT FROM mira_progress p WHERE p.task_id=t.id AND p.actor='system:jobs:'||r.id::text
                AND p.created_at >= $1::timestamptz-interval '24 hours')
            AND NOT EXISTS (SELECT FROM mira_code_jobs j JOIN mira_tool_receipts receipt ON receipt.id=j.source_receipt_id
                WHERE receipt.run_id=r.id AND j.state NOT IN ('completed','failed','cancelled','needs_attention'))
        )))
        OR (e.action='run.recovery_requested' AND r.state='needs_attention')
        OR (e.action='run.recovery_exhausted' AND r.state='needs_attention' AND r.task_id IS NOT NULL
            AND NOT EXISTS (SELECT FROM mira_progress p WHERE p.id=e.id)
            AND NOT EXISTS (SELECT FROM edits a WHERE a.owner=r.owner AND a.target=t.id::text
                AND a.created_at>=r.started_at AND (r.task_change_id IS NULL OR a.id>r.task_change_id))))
    -- A pending approval or job already has an owner. Resume once all have settled.
    AND NOT EXISTS (SELECT FROM mira_tool_receipts pending WHERE pending.run_id=r.id AND
        (pending.proposal ? 'follow' OR (pending.tool IN ('mira_service_restart_propose','mira_backup_propose','mira_mail_organize_propose') AND pending.state='awaiting_approval')))
    AND ($2::uuid IS NULL OR e.id=$2)
    AND e.created_at<=$1::timestamptz
    AND (e.action='run.check_pending' OR e.created_at >= $1::timestamptz-interval '24 hours')
    AND r.manual AND r.automation_id IS NULL AND r.state IN ('completed','needs_attention') AND NOT r.cancel_requested AND r.approval_revoked_at IS NULL
    -- Assignments have one turn. Their caller receives even an interrupted result.
    AND c.parent_run_id IS NULL AND c.archived_at IS NULL AND c.deleted_at IS NULL
    -- A later turn can be answering an assignment. Its limits must still be live,
    -- including for recovery requests recorded before an archive and restore.
    AND (r.ceiling_conversation_id IS NULL OR EXISTS (
        SELECT FROM mira_conversations delegated
        JOIN mira_runs parent ON parent.id=delegated.parent_run_id AND parent.owner=r.owner AND parent.conversation_id=c.id
        JOIN mira_runs child ON child.conversation_id=delegated.id AND child.owner=r.owner
        WHERE delegated.id=r.ceiling_conversation_id AND delegated.owner=r.owner
            AND delegated.archived_at IS NULL AND delegated.deleted_at IS NULL
            AND NOT parent.cancel_requested AND parent.approval_revoked_at IS NULL
            AND NOT child.cancel_requested AND child.approval_revoked_at IS NULL))
    AND (r.task_id IS NULL OR (t.status='in_progress' AND t.assignee='mira' AND t.conversation_id=c.id AND t.deleted_at IS NULL
        AND (t.work_stopped_at IS NULL OR t.work_stopped_at<r.created_at)
        AND (NOT r.task_auto_started OR (t.auto_start AND (t.auto_start_revoked_at IS NULL OR t.auto_start_revoked_at<r.created_at)))))
    AND NOT EXISTS (SELECT FROM mira_tasks other WHERE other.conversation_id=c.id AND other.owner=r.owner
        AND other.deleted_at IS NULL AND other.id IS DISTINCT FROM r.task_id)
    -- Another agent answering the same message does not take the work over, so a
    -- check one of them started still brings it back once the round has ended.
    AND NOT EXISTS (SELECT FROM mira_runs n WHERE n.owner=r.owner AND (n.conversation_id=c.id OR n.task_id=r.task_id)
        AND (n.id>r.id OR n.state IN ('queued','running'))
        AND NOT (n.state IN ('completed','failed','needs_attention') AND n.user_message_id=r.user_message_id
            AND (EXISTS (SELECT FROM mira_addressees q WHERE q.owner=r.owner AND q.run_id=n.id AND q.message_id=r.user_message_id)
                OR EXISTS (SELECT FROM mira_audit a WHERE a.id=n.id AND a.owner=n.owner
                    AND a.actor='mira:scheduler' AND a.action='run.recovery_queued' AND a.target=n.id::text)))
        -- A late assignment answer gets its own message. It cannot replace
        -- the original task's pending check or authorize a different turn.
        AND NOT EXISTS (
            SELECT FROM mira_chat_inputs i
            JOIN mira_conversations child ON child.id=i.ceiling_conversation_id AND child.owner=i.owner
            JOIN mira_runs answer ON answer.conversation_id=child.id AND answer.owner=child.owner
            WHERE e.action='run.check_pending' AND n.state='completed' AND n.task_id=r.task_id
              AND n.conversation_id=c.id AND NOT n.cancel_requested AND n.approval_revoked_at IS NULL
              AND i.id=n.user_message_id AND i.owner=n.owner AND i.conversation_id=c.id
              AND i.run_id=n.id AND i.handoff AND i.state='continued'
              AND child.id=n.ceiling_conversation_id AND child.parent_run_id=r.id AND child.reported_at IS NOT NULL
              AND child.archived_at IS NULL AND child.deleted_at IS NULL
              AND NOT answer.cancel_requested AND answer.approval_revoked_at IS NULL
              AND NOT EXISTS (SELECT FROM mira_chat_inputs g WHERE g.owner=n.owner AND g.conversation_id=c.id
                              AND g.run_id=n.id AND g.id<>i.id)))
    AND NOT EXISTS (SELECT FROM mira_addressees q WHERE q.owner=r.owner AND q.conversation_id=c.id AND q.state='pending')
    AND NOT EXISTS (SELECT FROM mira_chat_inputs i WHERE i.owner=r.owner AND i.conversation_id=c.id
        AND (i.state IN ('pending','sending') OR (i.run_id=r.id AND i.state='stopped')))
    AND NOT EXISTS (SELECT FROM mira_runs other WHERE other.owner=r.owner AND other.conversation_id=c.id
        AND other.task_id IS NOT NULL AND other.task_id IS DISTINCT FROM r.task_id)
    AND NOT EXISTS (SELECT FROM edits a WHERE a.owner=r.owner AND a.target=t.id::text AND a.created_at>=r.finished_at
        AND a.action IN ('task.progress_added','task.progress_edited','task.resume_requested'))
    AND NOT EXISTS (SELECT FROM jsonb_array_elements_text(m.attachment_ids) f WHERE NOT EXISTS
        (SELECT FROM mira_attachments a WHERE a.id=f.value::uuid AND a.owner=r.owner AND a.ready_at IS NOT NULL AND a.deleted_at IS NULL))
    -- A running check will supply a result. A draft, failed attempt or unresolved
    -- receipt is evidence for Mira to inspect as soon as the conversation resumes.
    AND (e.action='run.check_pending' OR NOT EXISTS (
        SELECT FROM mira_code_jobs j WHERE j.owner=r.owner AND j.conversation_id=c.id
        AND j.created_at>=r.created_at AND j.state IN ('queued','running')))
    AND NOT EXISTS (SELECT FROM mira_runs used WHERE used.request_key=r.owner||':'||e.id::text)
)
SELECT * FROM candidates a ORDER BY CASE WHEN a.id>COALESCE(
    (SELECT after_id FROM mira_task_continuation_cursor WHERE id=1),
    '00000000-0000-0000-0000-000000000000'::uuid) THEN 0 ELSE 1 END,a.id LIMIT 20
