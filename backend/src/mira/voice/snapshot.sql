 AND c.id=$2
), attention AS (
    SELECT t.* FROM pending t JOIN active a ON a.id=t.run_id WHERE a.current
)
SELECT a.state,
    EXISTS (SELECT FROM attention) AS waiting,
    EXISTS (SELECT FROM attention WHERE proposal->>'oneUse'='true') AS confirming,
    p.id AS answer_id,
    CASE WHEN a.current AND a.state='completed' AND m.state='completed'
        AND NOT coalesce((m.parts->-1->>'commentary')::boolean,false)
        THEN substring(m.content FROM p.offset+1) END AS answer,
    -- The reply index and the text must come from the same checkpoint. Use
    -- character offsets, including the open-ended last part during streaming.
    CASE WHEN a.current AND m.state IN ('streaming','completed') THEN (
        SELECT jsonb_agg(jsonb_build_object('id',n.id,'text',n.text) ORDER BY n.pos) FROM (
            SELECT part.id,part.offset AS pos,
                substring(m.content FROM part.offset+1 FOR coalesce(part.end_offset-part.offset,length(m.content))) AS text
            FROM mira_message_replies part
            JOIN jsonb_array_elements(m.parts) item ON item->>'id'=part.id::text
            WHERE part.message_id=m.id AND part.conversation_id=$2
                AND part.completed AND item->'commentary'='true'::jsonb
            ORDER BY part.offset DESC LIMIT 12
        ) n
    ) END AS notices,
    -- Only status metadata. No reasoning, commands, tool output or screenshots.
    CASE WHEN a.current AND a.state='running' THEN jsonb_build_object(
        'phase', a.activity->>'phase',
        'step', jsonb_path_query_first(a.activity, '$.plan[*] ? (@.status == "inProgress").step'),
        'tools', (SELECT jsonb_agg(action ORDER BY action.id) FROM (
            SELECT receipt.id,receipt.tool,receipt.state FROM mira_tool_receipts receipt
            WHERE receipt.run_id=a.id AND receipt.tool<>'mira_request_user_input'
                AND (receipt.state<>'awaiting_approval' OR EXISTS (SELECT FROM attention WHERE id=receipt.id))
            ORDER BY receipt.id DESC LIMIT 4
        ) action)
    ) END AS activity,
    t.id,t.input_hash,t.tool,t.proposal
FROM active a JOIN mira_messages m ON m.id=a.assistant_message_id AND m.conversation_id=$2
    AND m.role='assistant' AND m.speech_id IS NULL
LEFT JOIN mira_message_replies p ON p.message_id=m.id AND p.end_offset IS NULL
LEFT JOIN attention t ON t.total=1 AND t.created_at>clock_timestamp()-interval '2 minutes'
