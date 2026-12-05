WITH edits AS (
    SELECT DISTINCT ON (a.owner,a.target,a.action) a.id,a.owner,a.target,a.action,a.created_at
    FROM mira_audit a
    WHERE a.actor='human:'||a.owner
        AND a.action IN ('task.auto_start_requested','task.resume_requested','task.updated','task.progress_added')
        AND a.created_at>($1::timestamptz - interval '24 hours') AND a.created_at<($1::timestamptz + interval '1 millisecond')
    ORDER BY a.owner,a.target,a.action,a.id DESC
)
SELECT a.id,a.owner,t.id AS task_id,t.task_number AS task_number,r.id AS run_id,t.conversation_id AS conversation_id,a.action,p.content AS note
FROM edits a JOIN mira_tasks t ON t.id::text=a.target AND t.owner=a.owner
LEFT JOIN mira_progress p ON p.id=a.id AND p.task_id=t.id AND p.actor='human:'||t.owner
LEFT JOIN LATERAL (
    SELECT * FROM mira_runs WHERE owner=t.owner AND task_id=t.id AND manual
        AND automation_id IS NULL AND conversation_id=t.conversation_id
    ORDER BY id DESC LIMIT 1
) r ON true
LEFT JOIN mira_conversations c ON c.id=t.conversation_id AND c.owner=t.owner
WHERE ($2::uuid IS NULL OR a.id=$2) AND t.deleted_at IS NULL AND t.assignee='mira' AND t.status NOT IN ('blocked','done')
    AND (t.conversation_id IS NULL OR (c.id IS NOT NULL AND c.deleted_at IS NULL AND c.archived_at IS NULL))
    AND ((a.action='task.auto_start_requested' AND t.auto_start
        AND (t.work_stopped_at IS NULL OR t.work_stopped_at<=a.created_at)
        AND NOT EXISTS (SELECT 1 FROM mira_audit requested WHERE requested.owner=t.owner AND requested.target=t.id::text
            AND requested.actor='human:'||requested.owner AND requested.action='task.run_requested' AND requested.created_at>=a.created_at)
        AND NOT EXISTS (SELECT 1 FROM mira_runs newer WHERE newer.owner=t.owner AND newer.task_id=t.id AND newer.manual AND newer.created_at>a.created_at))
    OR (a.action<>'task.auto_start_requested' AND r.created_at<=a.created_at
    AND EXISTS (SELECT 1 FROM mira_audit started WHERE started.owner=t.owner AND started.target=t.id::text
        AND ((started.actor='human:'||started.owner AND started.action='task.run_requested') OR (started.actor='mira:scheduler' AND started.action='task.auto_started')) AND started.created_at<=a.created_at)
    AND ((a.action='task.resume_requested' AND t.status='in_progress')
        OR (a.action='task.progress_added' AND r.state IN ('needs_attention','failed','interrupted')
            AND t.status='in_progress' AND a.created_at>r.finished_at
            AND (t.work_stopped_at IS NULL OR a.created_at>t.work_stopped_at))
        OR (r.state='completed' AND (r.task_change_id IS NULL OR a.id>r.task_change_id)
            AND a.created_at>=r.started_at
            AND (a.created_at<=r.finished_at OR (a.action='task.progress_added' AND t.status='in_progress'))
            AND (t.work_stopped_at IS NULL OR t.work_stopped_at<r.created_at)))))
    AND NOT EXISTS (SELECT 1 FROM mira_runs used WHERE used.request_key=a.owner||':'||a.id::text)
    AND NOT EXISTS (SELECT 1 FROM mira_chat_inputs i WHERE i.owner=a.owner AND i.conversation_id=t.conversation_id
        AND i.state IN ('pending','sending') AND i.id<a.id)
    AND NOT EXISTS (SELECT 1 FROM mira_audit stopped WHERE stopped.owner=a.owner
        AND stopped.target=r.id::text AND stopped.action='run.cancel_requested' AND stopped.created_at>=a.created_at)
ORDER BY CASE WHEN a.id>COALESCE(
    (SELECT after_id FROM mira_task_continuation_cursor WHERE id=1),
    '00000000-0000-0000-0000-000000000000'::uuid) THEN 0 ELSE 1 END,a.id LIMIT 20
