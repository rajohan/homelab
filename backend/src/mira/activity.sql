WITH conversation AS (
    SELECT c.id FROM mira_conversations c WHERE c.id=$2 AND c.owner=$1 AND c.deleted_at IS NULL
), runs AS (
    SELECT r.id FROM conversation JOIN mira_runs r ON r.conversation_id=conversation.id AND r.owner=$1
), events AS NOT MATERIALIZED (
    SELECT t.id,t.run_id,'tool' AS kind,t.tool,t.state,ARRAY[t.message] AS messages,t.created_at,
        t.file_change->>'path' AS "filePath",t.command_record-ARRAY['stdout','stderr','log'] AS command,
        CASE WHEN t.tool='mira_service_restart_propose' AND t.state='approved' AND t.proposal->>'state'='queued'
            THEN t.proposal-'state' END AS maintenance_receipt
    FROM runs JOIN mira_tool_receipts t ON t.run_id=runs.id
    UNION ALL
    SELECT n.id,n.run_id,'note','Work note','succeeded',
        CASE WHEN n.content ~ '^\*\*[^*\n]+\*\*(\n\n\*\*[^*\n]+\*\*)+$' THEN string_to_array(n.content,E'\n\n') ELSE ARRAY[n.content] END,
        n.created_at,NULL::text,NULL::jsonb,NULL::jsonb
    FROM runs JOIN mira_work_notes n ON n.run_id=runs.id
), candidates AS (
    SELECT * FROM events WHERE ($3::uuid IS NULL OR (created_at,id)<(SELECT created_at,id FROM events WHERE id=$3))
    ORDER BY created_at DESC,id DESC LIMIT 31
), page AS (
    SELECT * FROM candidates ORDER BY created_at DESC,id DESC LIMIT 30
)
SELECT jsonb_build_object(
    'total',(SELECT coalesce(sum(cardinality(messages)),0)::int FROM events),
    'nextCursor',CASE WHEN (SELECT count(*) FROM candidates)>30 THEN (SELECT id FROM page ORDER BY created_at,id LIMIT 1) END,
    'rows',coalesce((SELECT jsonb_agg(jsonb_build_object(
        'id',CASE WHEN m.ordinality=1 THEN p.id::text ELSE p.id::text||':'||(m.ordinality-1)::text END,
        'runId',p.run_id,'kind',p.kind,'tool',p.tool,'state',p.state,'message',m.message,'createdAt',p.created_at::text,
        'filePath',p."filePath",'command',p.command,'maintenanceReceipt',p.maintenance_receipt
    ) ORDER BY p.created_at,p.id,m.ordinality) FROM page p CROSS JOIN LATERAL unnest(p.messages) WITH ORDINALITY m(message,ordinality)),'[]'::jsonb)
) FROM conversation
