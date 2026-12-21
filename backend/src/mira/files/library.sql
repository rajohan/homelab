-- One owner's files whose name contains $2, each with its type and source, and the page
-- after $3 that matches type $4 and source $5. With $7 it also counts the files of every
-- source and, within source $5, of every type. The type rules use the extension lists
-- $8 to $13 of library.rs, so the dashboard and MCP group files the same way. $14 to $17
-- say whether the caller may read conversations, agents, automations and tasks: a file's
-- source names them only then, and the counts by them are left out otherwise.
WITH owned AS MATERIALIZED (
    SELECT a.id,a.name,a.media_type,a.bytes,a.created_at,a.work_run_id,a.work_job_id,
        CASE WHEN a.media_type LIKE 'image/%' THEN 'image'
            WHEN a.media_type LIKE 'audio/%' OR a.media_type LIKE 'video/%' THEN 'audioVideo'
            WHEN a.media_type IN ('application/vnd.openxmlformats-officedocument.spreadsheetml.sheet','application/vnd.oasis.opendocument.spreadsheet') THEN 'spreadsheet'
            WHEN a.media_type='application/pdf' OR a.media_type LIKE 'application/vnd.openxmlformats-officedocument.%'
                OR a.media_type LIKE 'application/vnd.oasis.opendocument.%' THEN 'document'
            WHEN n.extension=ANY($8) THEN 'audioVideo'
            WHEN n.extension=ANY($9) THEN 'document'
            WHEN n.extension=ANY($10) THEN 'spreadsheet'
            WHEN n.extension=ANY($11) OR n.base=ANY($12) OR n.base LIKE ANY($13) THEN 'code'
            ELSE 'other' END AS category
    FROM mira_attachments a
    CROSS JOIN LATERAL (SELECT lower(a.name) AS base,lower(substring(a.name FROM '\.([^.]+)$')) AS extension) n
    WHERE a.owner=$1 AND a.deleted_at IS NULL AND a.ready_at IS NOT NULL AND strpos(n.base,lower($2))>0
), sent AS MATERIALIZED (
    -- The earliest message of a live chat that carries each file, and the reply showing it.
    SELECT DISTINCT ON (f.id) f.id,m.role,m.id AS message,c.id AS chat,
        coalesce(m.attachment_replies->>e.value,m.id::text)::uuid AS reply
    FROM mira_conversations c
    JOIN mira_messages m ON m.conversation_id=c.id AND m.attachment_ids<>'[]'::jsonb
    CROSS JOIN LATERAL jsonb_array_elements_text(m.attachment_ids) e
    JOIN owned f ON f.id::text=e.value
    WHERE c.owner=$1 AND c.deleted_at IS NULL
    ORDER BY f.id,m.created_at,m.id
), linked AS MATERIALIZED (
    -- An operator's message makes a file an upload. A reply, or the code job or run whose
    -- work file it still is, makes it the work of that reply's or job's run. Without either
    -- the origin is unknown, as for an upload that was never sent.
    SELECT f.id,s.reply,s.id IS NOT NULL AS shared,
        s.id IS NULL AND (f.work_job_id IS NOT NULL OR f.work_run_id IS NOT NULL) AS work,
        CASE WHEN s.role='user' THEN 'upload'
            WHEN s.id IS NOT NULL OR j.id IS NOT NULL OR w.id IS NOT NULL THEN 'agent'
            ELSE 'unknown' END AS origin,
        coalesce(s.chat,j.conversation_id,w.conversation_id) AS chat,
        coalesce(made.id,t.run_id,w.id) AS run
    FROM owned f
    LEFT JOIN sent s ON s.id=f.id
    LEFT JOIN LATERAL (SELECT r.id FROM mira_runs r WHERE s.role='assistant' AND r.owner=$1
        AND r.conversation_id=s.chat AND r.assistant_message_id=s.message ORDER BY r.id LIMIT 1) made ON true
    LEFT JOIN mira_code_jobs j ON s.id IS NULL AND j.id=f.work_job_id AND j.owner=$1
    LEFT JOIN mira_tool_receipts t ON t.id=j.source_receipt_id
    LEFT JOIN mira_runs w ON s.id IS NULL AND j.id IS NULL AND w.id=f.work_run_id AND w.owner=$1
), files AS MATERIALIZED (
    SELECT f.id,f.name,f.media_type,f.bytes,f.created_at,f.category,l.shared,l.work,
        f.created_at>now()-interval '7 days' AS recent,
        CASE WHEN c.deleted_at IS NULL THEN c.id END AS chat,c.title,
        CASE WHEN c.deleted_at IS NULL THEN l.reply END AS reply,
        g.id AS agent,g.name AS agent_name,
        CASE WHEN NOT $15 OR r.id IS NULL THEN l.origin
            WHEN r.settings->>'agent' IS NOT NULL THEN 'specialist'
            WHEN c.parent_run_id IS NOT NULL THEN 'helper'
            WHEN c.id IS NOT NULL THEN 'mira'
            ELSE l.origin END AS origin,
        r.automation_id,au.title AS automation_title,r.task_id
    FROM owned f JOIN linked l ON l.id=f.id
    LEFT JOIN mira_conversations c ON c.id=l.chat AND c.owner=$1
    LEFT JOIN mira_runs r ON r.id=l.run AND r.owner=$1 AND r.conversation_id=l.chat
    LEFT JOIN mira_agents g ON g.owner=$1 AND g.id::text=r.settings->>'agent'
    LEFT JOIN mira_automations au ON au.id=r.automation_id AND au.owner=$1
), scoped AS (
    SELECT * FROM files WHERE CASE $5::text
        WHEN 'recent' THEN recent
        WHEN 'shared' THEN shared
        WHEN 'work' THEN work
        WHEN 'uploads' THEN origin='upload'
        WHEN 'mira' THEN origin='mira'
        WHEN 'agent' THEN agent IS NOT DISTINCT FROM $6::uuid
        WHEN 'automations' THEN automation_id IS NOT NULL
        WHEN 'tasks' THEN task_id IS NOT NULL
        WHEN 'notInChat' THEN chat IS NULL
        ELSE true END
)
SELECT coalesce((SELECT jsonb_agg(jsonb_build_object(
        'id',p.id,'name',p.name,'mediaType',p.media_type,'bytes',p.bytes,
        'createdAt',p.created_at::text,'category',p.category,'origin',p.origin,
        'agent',CASE WHEN $15 AND p.agent IS NOT NULL
            THEN jsonb_build_object('id',p.agent,'name',p.agent_name) END,
        'automation',CASE WHEN $16 AND p.automation_title IS NOT NULL
            THEN jsonb_build_object('id',p.automation_id,'name',p.automation_title) END,
        'conversation',CASE WHEN $14 AND p.chat IS NOT NULL
            THEN jsonb_build_object('id',p.chat,'title',p.title,'messageId',p.reply) END
    ) ORDER BY p.created_at DESC,p.id DESC) FROM (
        SELECT * FROM scoped WHERE ($4::text IS NULL OR category=$4)
            AND ($3::uuid IS NULL OR (created_at,id)<(SELECT created_at,id FROM mira_attachments WHERE id=$3 AND owner=$1))
        ORDER BY created_at DESC,id DESC LIMIT 31) p),'[]'::jsonb) AS rows,
    CASE WHEN $7 THEN (SELECT jsonb_build_object(
        'sources',jsonb_build_object(
            'all',count(*),
            'recent',count(*) FILTER (WHERE recent),
            'shared',CASE WHEN $14 THEN count(*) FILTER (WHERE shared) END,
            'work',CASE WHEN $14 THEN count(*) FILTER (WHERE work) END,
            'uploads',count(*) FILTER (WHERE origin='upload'),
            'mira',CASE WHEN $15 THEN count(*) FILTER (WHERE origin='mira') END,
            'automations',CASE WHEN $16 THEN count(*) FILTER (WHERE automation_id IS NOT NULL) END,
            'tasks',CASE WHEN $17 THEN count(*) FILTER (WHERE task_id IS NOT NULL) END,
            'notInChat',CASE WHEN $14 THEN count(*) FILTER (WHERE chat IS NULL) END,
            'agents',CASE WHEN $15 THEN coalesce((SELECT jsonb_agg(jsonb_build_object('id',a.agent,'name',a.name,'count',a.count) ORDER BY lower(a.name),a.agent)
                FROM (SELECT agent,min(agent_name) AS name,count(*) AS count FROM files WHERE agent IS NOT NULL GROUP BY agent) a),'[]'::jsonb) END),
        'types',(SELECT jsonb_build_object(
            'all',count(*),
            'image',count(*) FILTER (WHERE category='image'),
            'document',count(*) FILTER (WHERE category='document'),
            'code',count(*) FILTER (WHERE category='code'),
            'spreadsheet',count(*) FILTER (WHERE category='spreadsheet'),
            'audioVideo',count(*) FILTER (WHERE category='audioVideo'),
            'other',count(*) FILTER (WHERE category='other')) FROM scoped))
    FROM files) END AS counts
