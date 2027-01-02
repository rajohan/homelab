WITH page AS MATERIALIZED (
    SELECT p.*,c.parent_run_id FROM mira_message_replies p
    JOIN mira_messages m ON m.id=p.message_id AND m.conversation_id=p.conversation_id
    JOIN mira_conversations c ON c.id=p.conversation_id
    WHERE c.owner=$1 AND c.id=$2 AND c.deleted_at IS NULL
        AND (m.speech_id IS NULL OR NOT EXISTS (
            SELECT FROM jsonb_array_elements(m.parts) phrase
            WHERE phrase->>'id'=p.id::text AND phrase->>'inTranscript'='true'
        ))
        AND ($3::uuid IS NULL OR p.id<$3)
    ORDER BY p.id DESC LIMIT 50
), replies AS (
    SELECT p.id,m.id AS message_id,p.parent_run_id,
        CASE WHEN part.value->>'role' IN ('user','assistant') THEN part.value->>'role' ELSE m.role END AS role,
        -- A question quoted in an answer belongs to the original asker.
        CASE WHEN m.role='user' THEN part.value->>'agent' END AS asker,
        CASE WHEN p.completed THEN 'completed'
             WHEN part.value->'completed'='false'::jsonb
                 THEN CASE WHEN m.state='completed' OR (p.end_offset IS NOT NULL AND m.state='streaming')
                     THEN 'interrupted' ELSE m.state END
             WHEN p.end_offset IS NOT NULL AND m.state IN ('streaming','completed') THEN 'completed'
             ELSE m.state END AS state,
        rtrim(substring(m.content FROM p.offset+1 FOR coalesce(p.end_offset,length(m.content))-p.offset),E' \t\n\r') AS content,
        p.created_at::text AS "createdAt",m.sender,
        CASE WHEN m.role='user' AND m.speech_id IS NOT NULL AND m.parts<>'[]'::jsonb THEN p.id ELSE m.speech_id END AS "speechId",
        CASE WHEN m.role='assistant' AND m.speech_id IS NOT NULL THEN part.value->>'spokenFor' END AS "spokenFor",
        CASE WHEN m.role='user' AND p.parent_run_id IS NULL THEN m.work_context->'reference' END AS "followUp",
        CASE WHEN p.end_offset IS NULL THEN m.suggestion END AS suggestion,p.end_offset IS NULL AS final_part,
        coalesce((SELECT jsonb_agg(a.value ORDER BY a.ordinality) FROM jsonb_array_elements_text(m.attachment_ids) WITH ORDINALITY a
            WHERE coalesce(m.attachment_replies->>a.value,m.id::text)=p.id::text),'[]'::jsonb) AS "attachmentIds"
    FROM page p JOIN mira_messages m ON m.id=p.message_id
    LEFT JOIN LATERAL (SELECT value FROM jsonb_array_elements(m.parts)
        WHERE value->>'id'=p.id::text LIMIT 1) part ON true
)
SELECT (to_jsonb(replies)-'parent_run_id'-'message_id'-'sender'-'suggestion'-'asker'-'final_part') || CASE WHEN replies.role='user' AND replies.sender IS NOT NULL
    THEN jsonb_build_object('sender',replies.sender) ELSE '{}'::jsonb END
    || CASE WHEN i.id IS NULL THEN '{}'::jsonb
        ELSE jsonb_build_object('delivery',jsonb_build_object('runId',i.run_id,'state',i.state)
             || CASE WHEN i.step_number IS NULL THEN '{}'::jsonb ELSE jsonb_build_object(
                'step',jsonb_build_object('number',i.step_number,'label',i.step_label)) END) END
    || CASE WHEN replies.role='assistant' AND replies.state='completed' AND replies.suggestion IS NOT NULL
    THEN jsonb_build_object('suggestion',replies.suggestion) ELSE '{}'::jsonb END
    || CASE WHEN replies.role<>'assistant' THEN '{}'::jsonb
        WHEN coalesce(replies.asker,r.settings->>'agent') IS NOT NULL
            THEN jsonb_build_object('agent',coalesce(a.name,'Former specialist'))
        WHEN replies.parent_run_id IS NOT NULL THEN jsonb_build_object('agent','Helper')
        ELSE '{}'::jsonb END
    || CASE WHEN replies.final_part
        AND jsonb_array_length(coalesce(r.effective_settings->'unavailable','[]'::jsonb))>0
        AND NOT r.effective_settings->'unavailable'
            @> jsonb_build_array(jsonb_build_object('model',r.effective_settings->>'model'))
        THEN jsonb_build_object('fallback',jsonb_build_object('model',r.effective_settings->>'model',
            'name',r.effective_settings->>'name','unavailable',r.effective_settings->'unavailable'))
        ELSE '{}'::jsonb END
FROM replies
LEFT JOIN mira_chat_inputs i ON i.id=replies.message_id AND i.owner=$1 AND i.conversation_id=$2
    AND replies.role='user' AND replies.sender IS NULL
-- Look up the actual turn once for both the author and any fallback model.
LEFT JOIN mira_runs r ON r.assistant_message_id=replies.message_id AND r.conversation_id=$2
    AND r.owner=$1 AND replies.role='assistant'
LEFT JOIN mira_agents a ON a.owner=$1 AND a.id::text=coalesce(replies.asker,r.settings->>'agent')
ORDER BY replies.id DESC
