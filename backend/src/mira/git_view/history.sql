-- One row per publication or standalone check. A proposal and its job may
-- share an ID, so preserve the kind in the cursor even for tied timestamps.
WITH checked AS (
    SELECT j.id,j.state,j.created_at,j.updated_at,j.content->>'title' AS title,
        j.content->'inputs'->0->>'id' AS input,
        j.outcome='completed' AND j.state='completed' AND j.cleanup='confirmed'
            AND j.exit_code=0 AND j.phase='closed' AND NOT j.cancel_requested AS passed,
        (SELECT a.id FROM jsonb_array_elements(j.files) f
            JOIN mira_attachments a ON a.owner=j.owner AND a.id::text=f->>'id'
                AND a.deleted_at IS NULL AND a.ready_at IS NOT NULL
            WHERE f->>'name'='changes.txt' AND a.name='changes.txt' LIMIT 1) AS patch
    FROM mira_code_jobs j WHERE j.owner=$1 AND (j.conversation_id=ANY($2) OR j.task_id=$3)
), events AS (
    SELECT t.id,r.conversation_id,t.created_at,t.file_change AS change,t.tool
    FROM mira_runs r JOIN mira_tool_receipts t ON t.run_id=r.id
    WHERE r.owner=$1 AND r.conversation_id=ANY($2) AND t.state='succeeded' AND t.file_change IS NOT NULL
), recorded AS (
    SELECT p.created_at,p.id,'publication' AS kind,p.content->>'title' AS title,p.state,
        coalesce(p.number,(p.observation->'pullRequest'->>'number')::integer) AS number,
        p.content->>'commit' AS base,p.commit AS head,p.branch,j.id AS check_id,j.state AS check_state,
        coalesce(j.passed,false) AS passed,j.patch,NULL::uuid AS plan,NULL::text AS path,
        p.updated_at
    FROM mira_code_publications p LEFT JOIN checked j ON j.id=p.check_id
    WHERE p.owner=$1 AND (p.conversation_id=ANY($2) OR (p.conversation_id IS NULL AND j.id IS NOT NULL))
    UNION ALL
    SELECT j.created_at,j.id,'check',j.title,j.state,NULL,NULL,NULL,NULL,
        j.id,j.state,coalesce(j.passed,false),j.patch,NULL,NULL,j.updated_at
    FROM checked j WHERE NOT EXISTS (
        SELECT FROM mira_code_publications p WHERE p.owner=$1 AND p.check_id=j.id AND (p.conversation_id=ANY($2) OR p.conversation_id IS NULL)
    )
    UNION ALL
    SELECT e.created_at,e.id,'snapshot','Workspace snapshot','captured',NULL,e.change->>'commit',
        NULL,NULL,NULL,NULL,false,NULL,a.id,NULL,e.created_at
    FROM events e LEFT JOIN mira_attachments a ON a.id::text=e.change->>'editsId'
        AND a.owner=$1 AND a.ready_at IS NOT NULL AND a.deleted_at IS NULL
    WHERE e.tool='mira_code_workspace_snapshot'
        AND NOT EXISTS(SELECT FROM checked j WHERE j.input=e.change->>'editsId')
    UNION ALL
    SELECT e.created_at,e.id,'edit','Workspace edit','edited',NULL,NULL,NULL,NULL,NULL,NULL,false,
        NULL,NULL,e.change->>'path',e.created_at
    FROM (SELECT DISTINCT ON (change->>'path') * FROM events
        WHERE tool IN ('mira_checkout_edit','mira_checkout_write') AND change->>'path' IS NOT NULL
        ORDER BY change->>'path',created_at DESC,id DESC) e
    WHERE NOT EXISTS(SELECT FROM events s WHERE s.tool='mira_code_workspace_snapshot'
        AND s.change->'paths' ? (e.change->>'path') AND s.created_at>=e.created_at)
    UNION ALL
    SELECT l.created_at,l.id,'link','Linked pull request','linked',l.number,NULL,NULL,NULL,
        NULL,NULL,false,NULL,NULL,NULL,l.created_at
    FROM mira_git_links l WHERE l.owner=$1 AND (l.conversation_id=ANY($2) OR l.task_id=$3)
)
SELECT to_jsonb(entry) FROM (SELECT id,kind,title,state,number,base,head,branch,
    CASE WHEN kind='link' THEN EXISTS(SELECT FROM mira_git_links l WHERE l.id=recorded.id AND l.owner=$1 AND
        l.conversation_id IS NOT DISTINCT FROM $7 AND l.task_id IS NOT DISTINCT FROM $3) ELSE false END AS "canUnlink",
    check_id AS "checkId",check_state AS "checkState",passed,patch,plan,path,
    created_at AS "createdAt",updated_at AS "updatedAt"
    FROM recorded WHERE $4::timestamptz IS NULL OR (created_at,id,kind)<($4,$5,$6)
    ORDER BY created_at DESC,id DESC,kind DESC LIMIT 21) entry
