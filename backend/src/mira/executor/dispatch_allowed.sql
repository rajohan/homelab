SELECT EXISTS (
    SELECT 1
    FROM mira_runs r
    JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
    WHERE r.id=$1 AND c.archived_at IS NULL AND c.deleted_at IS NULL AND NOT r.cancel_requested
    AND (c.parent_run_id IS NULL OR (
        EXISTS(SELECT FROM chain WHERE parent_run_id IS NULL)
        AND NOT EXISTS(SELECT FROM chain WHERE NOT standing)))
    AND ((r.manual AND NOT r.task_resumed) OR NOT EXISTS (
        SELECT 1 FROM mira_switches s WHERE s.owner=r.owner AND s.key='autonomy' AND NOT s.enabled
    ))
    AND (
        (r.manual AND r.automation_id IS NULL AND (r.task_id IS NULL OR EXISTS (
            SELECT 1 FROM mira_tasks t WHERE t.id=r.task_id AND t.owner=r.owner AND t.deleted_at IS NULL
            AND (t.work_stopped_at IS NULL OR t.work_stopped_at<r.created_at)
        )))
        OR
        EXISTS (
            SELECT 1 FROM mira_automations a
            WHERE a.id=r.automation_id AND a.owner=r.owner AND a.deleted_at IS NULL AND a.kind=r.automation_kind
            AND (r.manual OR EXISTS (
                SELECT 1 FROM mira_switches s WHERE s.owner=a.owner AND s.key='automation:'||a.id::text AND s.enabled
            ))
            AND (a.schedule->>'event' IS DISTINCT FROM 'agentmail' OR EXISTS (
                SELECT 1 FROM mira_switches s WHERE s.owner=a.owner AND s.key='integration:agentmail' AND s.enabled
            ))
        )
        OR (NOT r.manual AND r.automation_id IS NULL AND r.task_id IS NULL AND EXISTS (
            SELECT 1 FROM mira_calendar_events e WHERE e.owner=r.owner AND e.mira_reminder_run_id=r.id AND e.mira_reminder_until>clock_timestamp()
        ))
    )
)
