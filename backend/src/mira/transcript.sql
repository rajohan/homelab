WITH page AS MATERIALIZED (
    SELECT p.* FROM mira_message_replies p
    JOIN mira_messages m ON m.id=p.message_id AND m.conversation_id=p.conversation_id
    JOIN mira_conversations c ON c.id=p.conversation_id
    WHERE c.owner=$1 AND c.id=$2 AND c.deleted_at IS NULL
        AND ($3::uuid IS NULL OR p.id<$3)
    ORDER BY p.id DESC LIMIT 50
), replies AS (
    SELECT p.id,m.id AS message_id,
        coalesce((SELECT part->>'role' FROM jsonb_array_elements(m.parts) part
            WHERE part->>'id'=p.id::text AND part->>'role' IN ('user','assistant') LIMIT 1),m.role) AS role,
        CASE WHEN p.completed THEN 'completed'
             WHEN EXISTS (SELECT 1 FROM jsonb_array_elements(m.parts) part
                 WHERE part->>'id'=p.id::text AND part->'completed'='false'::jsonb)
                 THEN CASE WHEN m.state='completed' OR (p.end_offset IS NOT NULL AND m.state='streaming')
                     THEN 'interrupted' ELSE m.state END
             WHEN p.end_offset IS NOT NULL AND m.state IN ('streaming','completed') THEN 'completed'
             ELSE m.state END AS state,
        rtrim(substring(m.content FROM p.offset+1 FOR coalesce(p.end_offset,length(m.content))-p.offset),E' \t\n\r') AS content,
        p.created_at::text AS "createdAt",m.sender,
        CASE WHEN p.end_offset IS NULL THEN m.suggestion END AS suggestion,p.end_offset IS NULL AS final_part,
        coalesce((SELECT jsonb_agg(a.value ORDER BY a.ordinality) FROM jsonb_array_elements_text(m.attachment_ids) WITH ORDINALITY a
            WHERE coalesce(m.attachment_replies->>a.value,m.id::text)=p.id::text),'[]'::jsonb) AS "attachmentIds"
    FROM page p JOIN mira_messages m ON m.id=p.message_id
)
SELECT (to_jsonb(replies)-'message_id'-'sender'-'suggestion'-'final_part') || CASE WHEN replies.role='user' AND replies.sender IS NOT NULL
    THEN jsonb_build_object('sender',replies.sender) ELSE '{}'::jsonb END
    || CASE WHEN replies.role='assistant' AND replies.state='completed' AND replies.suggestion IS NOT NULL
    THEN jsonb_build_object('suggestion',replies.suggestion) ELSE '{}'::jsonb END || CASE WHEN activity.tools OR activity.notes
    THEN jsonb_build_object('activity',to_jsonb(activity)) ELSE '{}'::jsonb END
    || CASE WHEN answered.agent IS NOT NULL
    THEN jsonb_build_object('agent',answered.agent) ELSE '{}'::jsonb END
    || CASE WHEN replies.final_part AND fell.fallback IS NOT NULL
    THEN jsonb_build_object('fallback',fell.fallback) ELSE '{}'::jsonb END
FROM replies
LEFT JOIN LATERAL (
    SELECT r.id AS "runId",
        EXISTS(SELECT 1 FROM mira_tool_receipts t WHERE t.run_id=r.id) AS tools,
        EXISTS(SELECT 1 FROM mira_work_notes n WHERE n.run_id=r.id) AS notes
    FROM mira_runs r WHERE r.assistant_message_id=replies.id AND r.conversation_id=$2 AND r.owner=$1
        AND replies.role='assistant' AND replies.message_id=replies.id
) activity ON true
LEFT JOIN LATERAL (
    SELECT a.name AS agent FROM mira_runs r
    JOIN mira_agents a ON a.owner=r.owner AND a.id::text=r.settings->>'agent'
    WHERE r.assistant_message_id=replies.message_id AND r.conversation_id=$2 AND r.owner=$1
        AND replies.role='assistant'
) answered ON true
-- A reply that a fallback model wrote names it and the models that could not run the turn.
LEFT JOIN LATERAL (
    SELECT jsonb_build_object('model',r.effective_settings->>'model','name',r.effective_settings->>'name',
        'unavailable',r.effective_settings->'unavailable') AS fallback
    FROM mira_runs r
    WHERE r.assistant_message_id=replies.message_id AND r.conversation_id=$2 AND r.owner=$1
        AND replies.role='assistant'
        AND jsonb_array_length(coalesce(r.effective_settings->'unavailable','[]'::jsonb))>0
        AND NOT r.effective_settings->'unavailable'
            @> jsonb_build_array(jsonb_build_object('model',r.effective_settings->>'model'))
) fell ON true
ORDER BY replies.id DESC
