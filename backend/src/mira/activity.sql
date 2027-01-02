, conversation AS (
    SELECT c.id FROM mira_conversations c WHERE c.id=$2 AND c.owner=$1 AND c.deleted_at IS NULL
), scope AS (
    -- Assignments are separate conversations. Only readers of both the
    -- conversation and its activity may follow them. A deleted parent cuts
    -- off its entire branch. UNION also guards against a malformed cycle.
    WITH RECURSIVE chats AS (
        SELECT id FROM conversation
        UNION
        SELECT c.id FROM chats t
        JOIN mira_runs p ON p.conversation_id=t.id AND p.owner=$1
        JOIN mira_conversations c ON c.parent_run_id=p.id AND c.owner=$1
        WHERE $5 AND c.deleted_at IS NULL
    )
    SELECT r.id,r.conversation_id,r.state,r.started_at,r.finished_at
    FROM chats c JOIN mira_runs r ON r.conversation_id=c.id AND r.owner=$1
), events AS NOT MATERIALIZED (
    -- A workspace refusal names other conversations in the operator's note.
    SELECT t.id,t.run_id,'tool' AS kind,t.tool,t.state,
        ARRAY[CASE WHEN $5 OR t.tool <> 'mira_code_workspace_open' THEN t.message END] AS messages,t.created_at,
        t.finished_at,t.file_path,t.command,t.maintenance_receipt,t.job_status
    FROM scope r JOIN receipts t ON t.run_id=r.id
    UNION ALL
    SELECT n.id,n.run_id,CASE WHEN n.event IS NULL THEN 'note' ELSE 'event' END,coalesce(n.event,'Work note'),
        CASE WHEN n.event IN ('review_changes','flow_blocked') THEN 'needs_attention' ELSE 'succeeded' END,
        CASE WHEN n.event IS NULL AND n.content ~ '^\*\*[^*\n]+\*\*(\n\n\*\*[^*\n]+\*\*)+$'
            THEN string_to_array(n.content,E'\n\n') ELSE ARRAY[n.content] END,
        n.created_at,NULL,NULL,NULL,NULL,NULL
    FROM scope r JOIN mira_work_notes n ON n.run_id=r.id WHERE n.event IS NULL OR $5
    UNION ALL
    -- Stable cursor IDs for events that already have a durable timestamp.
    SELECT md5(e.tool||r.id::text)::uuid,r.id,'event',e.tool,e.state,ARRAY[NULL::text],
        e.at,NULL,NULL,NULL,NULL,NULL
    FROM scope r CROSS JOIN LATERAL (VALUES
        (CASE WHEN r.conversation_id=$2 THEN 'run_started' ELSE 'assignment_started' END,'succeeded',r.started_at),
        (CASE WHEN r.conversation_id=$2 THEN 'run_finished' ELSE 'assignment_finished' END,r.state,r.finished_at)
    ) e(tool,state,at) WHERE $5 AND e.at IS NOT NULL
), candidates AS (
    SELECT * FROM events WHERE ($3::uuid IS NULL OR (created_at,id)<(SELECT created_at,id FROM events WHERE id=$3))
    ORDER BY created_at DESC,id DESC LIMIT 31
), page AS (
    SELECT * FROM candidates ORDER BY created_at DESC,id DESC LIMIT 30
)
SELECT jsonb_build_object(
    'total',(SELECT coalesce(sum(cardinality(messages)),0)::int FROM events),
    'working',$5 AND EXISTS(SELECT FROM scope WHERE state IN ('queued','running')),
    'nextCursor',CASE WHEN (SELECT count(*) FROM candidates)>30 THEN (SELECT id FROM page ORDER BY created_at,id LIMIT 1) END,
    'rows',coalesce((SELECT jsonb_agg(jsonb_build_object(
        'id',CASE WHEN m.ordinality=1 THEN p.id::text ELSE p.id::text||':'||(m.ordinality-1)::text END,
        'runId',p.run_id,'kind',p.kind,'tool',p.tool,'state',p.state,'jobStatus',p.job_status,'message',m.message,
        'agent',a.agent,'createdAt',p.created_at::text,'finishedAt',p.finished_at::text,
        'filePath',p.file_path,'command',p.command,'maintenanceReceipt',p.maintenance_receipt,
        'codeJobId',CASE WHEN $4::boolean AND p.kind='tool'
            AND p.tool IN ('mira_code_edit','mira_code_check','mira_code_read_sources')
            THEN (SELECT (array_agg(j.id))[1] FROM mira_code_jobs j
                WHERE j.owner=$1 AND j.conversation_id=coalesce(a.conversation_id,$2) AND j.source_receipt_id=p.id
                HAVING count(*)=1)
        END
    ) ORDER BY p.created_at,p.id,m.ordinality) FROM page p LEFT JOIN actors a ON a.id=p.run_id
    CROSS JOIN LATERAL unnest(p.messages) WITH ORDINALITY m(message,ordinality)),'[]'::jsonb)
) FROM conversation
