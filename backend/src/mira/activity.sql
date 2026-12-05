WITH live AS (
    SELECT r.id FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
    WHERE r.id=$2 AND r.owner=$1 AND c.deleted_at IS NULL
), events AS NOT MATERIALIZED (
    SELECT t.id,'tool' AS kind,t.tool,t.state,ARRAY[t.message] AS messages,t.created_at,
        t.file_change->>'path' AS "filePath",t.command_record-ARRAY['stdout','stderr','log'] AS command,
        CASE WHEN t.tool='mira_service_restart_propose' AND t.state='approved' AND t.proposal->>'state'='queued'
            THEN t.proposal-'state' END AS maintenance_receipt
    FROM live JOIN mira_tool_receipts t ON t.run_id=live.id
    WHERE $3 IN ('tools','timeline') AND ($4::uuid IS NULL OR t.agent_thread_id=$4)
    UNION ALL
    SELECT n.id,'note','Work note','succeeded',
        CASE WHEN n.content ~ '^\*\*[^*\n]+\*\*(\n\n\*\*[^*\n]+\*\*)+$' THEN string_to_array(n.content,E'\n\n') ELSE ARRAY[n.content] END,
        n.created_at,NULL::text,NULL::jsonb,NULL::jsonb
    FROM live JOIN mira_work_notes n ON n.run_id=live.id
    WHERE $3 IN ('notes','timeline') AND $4::uuid IS NULL
), candidates AS (
    SELECT * FROM events WHERE ($5::uuid IS NULL OR (created_at,id)<(SELECT created_at,id FROM events WHERE id=$5))
    ORDER BY created_at DESC,id DESC LIMIT 31
), page AS (
    SELECT * FROM candidates ORDER BY created_at DESC,id DESC LIMIT 30
)
SELECT jsonb_build_object(
    'total',(SELECT coalesce(sum(cardinality(messages)),0)::int FROM events),
    'nextCursor',CASE WHEN (SELECT count(*) FROM candidates)>30 THEN (SELECT id FROM page ORDER BY created_at,id LIMIT 1) END,
    'rows',coalesce((SELECT jsonb_agg(jsonb_build_object(
        'id',CASE WHEN m.ordinality=1 THEN p.id::text ELSE p.id::text||':'||(m.ordinality-1)::text END,
        'kind',p.kind,'tool',p.tool,'state',p.state,'message',m.message,'createdAt',p.created_at::text,
        'filePath',p."filePath",'command',p.command,'maintenanceReceipt',p.maintenance_receipt
    ) ORDER BY p.created_at,p.id,m.ordinality) FROM page p CROSS JOIN LATERAL unnest(p.messages) WITH ORDINALITY m(message,ordinality)),'[]'::jsonb)
) FROM live
