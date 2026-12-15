-- One row per assignment in the board, regardless of how many times a
-- specialist has corrected their work. A retry can delegate work too.
WITH RECURSIVE tree AS (
    SELECT c.id,c.flow_run_id,p.conversation_id AS asked_in,
        NULL::text AS requester,ARRAY[]::uuid[] AS parents
    FROM mira_conversations c
    JOIN mira_runs p ON p.id=c.parent_run_id AND p.owner=c.owner
    JOIN mira_conversations root ON root.id=p.conversation_id AND root.owner=p.owner
    WHERE c.owner=$1 AND root.id=$2 AND root.deleted_at IS NULL AND c.deleted_at IS NULL
    UNION ALL
    SELECT c.id,c.flow_run_id,coalesce(t.flow_run_id,t.id),
        CASE WHEN t.flow_run_id IS NOT NULL THEN p.settings->>'agent' END,
        t.parents || coalesce(t.flow_run_id,t.id)
    FROM tree t
    JOIN mira_runs p ON p.conversation_id=t.id AND p.owner=$1
    JOIN mira_conversations c ON c.parent_run_id=p.id AND c.owner=$1
    WHERE c.deleted_at IS NULL AND cardinality(t.parents)<2
),
-- The current work conversation of each step stays on that step. The very
-- first conversation can itself be an earlier attempt after a correction.
flows AS (
    SELECT f.id,f.state,ARRAY(
        SELECT (s->>'conversationId')::uuid
        FROM jsonb_array_elements(f.details->'trace'->'steps') s
        WHERE s->>'conversationId' IS NOT NULL
    ) AS current_work
    FROM tree t JOIN mira_flow_runs f ON f.id=t.id AND f.owner=$1
),
earlier AS (
    SELECT t.id,f.id AS flow
    FROM tree t JOIN flows f ON f.id=t.flow_run_id
    WHERE t.id<>ALL(f.current_work)
),
page AS (
    SELECT t.id,t.parents FROM tree t
    WHERE ($3::uuid IS NULL OR t.id<$3) AND CASE
        WHEN $5::uuid IS NOT NULL THEN t.id=$5
        WHEN $4::uuid IS NOT NULL THEN t.id IN (SELECT id FROM earlier WHERE flow=$4)
        ELSE t.flow_run_id IS NULL OR t.id=t.flow_run_id END
    ORDER BY t.id DESC LIMIT ($6::bigint+1)
),
-- Include older parents so each page works alone. Pin live work to the
-- first board page even when a busy sibling has started many subtasks.
wanted AS (
    SELECT * FROM (SELECT * FROM page ORDER BY id DESC LIMIT $6) batch
    UNION ALL
    SELECT coalesce(t.flow_run_id,t.id),t.parents FROM tree t
    WHERE $3 IS NULL AND $4 IS NULL AND $5 IS NULL AND (
        EXISTS (SELECT FROM mira_runs r WHERE r.conversation_id=t.id AND r.owner=$1
            AND r.state IN ('queued','running'))
        OR t.id IN (SELECT id FROM flows WHERE state IN ('working','reviewing'))
    )
),
picked AS (
    SELECT id FROM wanted
    UNION SELECT unnest(parents) FROM wanted WHERE $4 IS NULL AND $5 IS NULL
)
SELECT to_jsonb(s),CASE WHEN (SELECT count(*) FROM page)>$6
    THEN (SELECT id FROM page ORDER BY id DESC OFFSET ($6-1) LIMIT 1) END FROM (
    SELECT c.id AS "conversationId",t.asked_in AS "askedIn",c.depth,
        CASE WHEN t.requester IS NOT NULL THEN coalesce(g.name,'Former specialist') END AS "requestedBy",
        CASE WHEN $4 IS NULL AND $5 IS NULL THEN f.details->'trace' END AS flow,
        c.flow_run_id AS "flowRunId",
        coalesce(h.n,0) AS "earlierAttempts",
        coalesce(a.name,CASE WHEN r.settings->>'agent' IS NULL
            THEN 'Helper' ELSE 'Former specialist' END) AS agent,
        r.settings->>'agent' IS NULL AS helper,
        CASE WHEN r.state<>'queued' THEN
            coalesce(r.effective_settings->>'model',r.settings->>'model') END AS model,
        left(u.content,4000) AS assignment,r.state,r.cancel_requested AS "cancelRequested",
        coalesce(r.activity->'plan','[]'::jsonb) AS plan,
        r.activity->'planChange' AS "planChange",r.activity->>'stepStartedAt' AS "stepStartedAt",
        r.started_at::text AS "startedAt",r.message,
        CASE WHEN NOT $7 THEN m.content END AS reply,CASE WHEN NOT $7 THEN m.parts END AS parts,
        c.created_at::text AS "createdAt",r.finished_at::text AS "finishedAt"
    FROM picked k JOIN tree t ON t.id=k.id
    JOIN mira_conversations c ON c.id=t.id AND c.owner=$1
    LEFT JOIN (SELECT flow,count(*) AS n FROM earlier GROUP BY flow) h ON h.flow=t.id
    LEFT JOIN mira_flow_runs f ON f.id=t.id AND f.owner=$1
    JOIN LATERAL (SELECT * FROM mira_runs r WHERE r.conversation_id=t.id AND r.owner=$1
        ORDER BY r.id DESC LIMIT 1) r ON true
    JOIN mira_messages u ON u.id=r.user_message_id AND u.conversation_id=c.id
    JOIN mira_messages m ON m.id=r.assistant_message_id AND m.conversation_id=c.id
    LEFT JOIN mira_agents a ON a.owner=$1 AND a.id::text=r.settings->>'agent'
    LEFT JOIN mira_agents g ON g.owner=$1 AND g.id::text=t.requester
    ORDER BY c.id DESC
) s
