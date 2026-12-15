SELECT EXISTS (
    SELECT 1 FROM mira_events e JOIN mira_tasks t ON t.id=e.task_id AND t.owner=e.owner
    WHERE e.id=$1 AND e.owner=$2 AND t.id=$3 AND t.deleted_at IS NULL
        AND e.created_at>$4::timestamptz-interval '24 hours' AND e.created_at<=$4
        AND (
            (e.kind='task_due' AND t.status<>'done' AND t.due_at<=$4
                AND e.source_key=t.id::text||':'||t.due_at::text)
            OR (e.kind='task_changed' AND EXISTS (
                SELECT FROM LATERAL (
                    SELECT a.id FROM mira_audit a WHERE a.owner=t.owner AND a.target=t.id::text
                        AND a.actor='human:'||a.owner AND a.action IN ('task.created','task.updated','task.progress_added','task.progress_edited','task.progress_deleted')
                    ORDER BY a.created_at DESC NULLS LAST,a.id DESC NULLS LAST LIMIT 1
                ) latest
                WHERE latest.id::text=e.source_key AND NOT EXISTS (
                    SELECT FROM mira_runs work WHERE work.owner=t.owner AND work.task_id=t.id AND work.manual
                        AND (work.request_key=t.owner||':'||e.source_key OR work.task_change_id>=latest.id)
                )
            ))
        )
)
