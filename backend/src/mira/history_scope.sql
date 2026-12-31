WITH RECURSIVE chain AS (
    -- The run's conversation and each that delegated to the one before, and for a run that
    -- continues from an assignment's answer, that assignment's conversations as well: every
    -- one of them has to allow history.
    SELECT c.id,c.owner,c.parent_run_id,c.settings,0 AS level FROM mira_runs r
    JOIN mira_conversations c ON c.id IN (r.conversation_id,r.ceiling_conversation_id) AND c.owner=r.owner
    WHERE r.id=$1
    UNION ALL
    SELECT pc.id,pc.owner,pc.parent_run_id,pc.settings,chain.level+1 FROM chain
    JOIN mira_runs p ON p.id=chain.parent_run_id AND p.owner=chain.owner
    JOIN mira_conversations pc ON pc.id=p.conversation_id AND pc.owner=p.owner
    WHERE chain.level<3
), run AS (
    SELECT r.id,r.owner,r.conversation_id,r.user_message_id,r.assistant_message_id,
        (r.settings->>'useHistory' IS DISTINCT FROM 'false'
            AND NOT EXISTS(SELECT 1 FROM chain WHERE chain.settings->>'useHistory'='false')
            AND (r.ceiling_conversation_id IS NULL
                OR EXISTS(SELECT 1 FROM chain WHERE chain.id=r.ceiling_conversation_id))) AS history
    FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
    WHERE r.id=$1 AND r.lease_token=$2 AND r.state='running' AND NOT r.cancel_requested
        AND r.lease_expires_at>clock_timestamp() AND c.archived_at IS NULL AND c.deleted_at IS NULL
        AND r.automation_kind IS DISTINCT FROM 'improvement'
        AND NOT EXISTS(SELECT 1 FROM mira_calendar_events e WHERE e.owner=r.owner AND e.mira_reminder_run_id=r.id)
        AND NOT EXISTS(SELECT 1 FROM mira_event_deliveries d JOIN mira_events e ON e.id=d.event_id AND e.owner=r.owner WHERE d.run_id=r.id AND e.kind IN ('task_changed','task_due'))
), reply AS NOT MATERIALIZED (
    SELECT c.id AS chat,c.title,(c.id=r.conversation_id) AS current_chat,p.id,
        m.id AS source_id, p.offset,
        coalesce(part.value->>'role',m.role) AS role,
        CASE WHEN p.completed THEN 'completed'
             WHEN part.value->'completed'='false'::jsonb AND (m.state='completed' OR (p.end_offset IS NOT NULL AND m.state='streaming')) THEN 'interrupted'
             WHEN part.value->'completed' IS DISTINCT FROM 'false'::jsonb AND p.end_offset IS NOT NULL AND m.state IN ('streaming','completed') THEN 'completed'
             ELSE m.state END AS state,
        p.created_at, rtrim(substring(m.content FROM p.offset+1 FOR coalesce(p.end_offset,length(m.content))-p.offset),E' \t\n\r') AS body,
        m.content AS source_body,m.state AS source_state,
        CASE WHEN m.speech_id IS NOT NULL THEN
               CASE m.role WHEN 'user' THEN 'Caller (unverified speech)' ELSE 'Mira (unverified speech)' END
             WHEN coalesce(part.value->>'role',m.role)='user' THEN m.sender
             -- A question an answer quotes names the agent that asked it.
             WHEN m.role='user' AND part.value->>'agent' IS NOT NULL THEN coalesce(
                 (SELECT a.name FROM mira_agents a WHERE a.owner=c.owner AND a.id::text=part.value->>'agent'),'Former specialist')
             WHEN m.role='assistant' THEN (SELECT CASE WHEN w.settings->>'agent' IS NOT NULL THEN coalesce(a.name,'Former specialist')
                 WHEN c.parent_run_id IS NOT NULL THEN 'Helper' END
                 FROM mira_runs w LEFT JOIN mira_agents a ON a.owner=w.owner AND a.id::text=w.settings->>'agent'
                 WHERE w.assistant_message_id=m.id AND w.owner=c.owner AND w.conversation_id=c.id)
             WHEN c.parent_run_id IS NOT NULL THEN 'Helper' END AS author,
        coalesce((SELECT jsonb_agg(a.value ORDER BY a.ordinality) FROM jsonb_array_elements_text(m.attachment_ids) WITH ORDINALITY a
                  WHERE coalesce(m.attachment_replies->>a.value,m.id::text)=p.id::text),'[]'::jsonb) AS files,
        -- Who reacted to it with which emoji, in one short line such as
        -- "👍 operator, Ada; 🎉 Mira".
        (SELECT left(string_agg(g.emoji||' '||g.who,'; ' ORDER BY g.first,g.emoji),240) FROM (
            SELECT x.emoji,min(x.created_at) AS first,string_agg(CASE x.reactor WHEN 'operator' THEN 'operator'
                WHEN 'mira' THEN 'Mira' ELSE a.name END,', ' ORDER BY x.created_at,x.id) AS who
            FROM mira_message_reactions x LEFT JOIN mira_agents a ON a.id=x.agent_id
            WHERE x.message_id=m.id AND x.reply_id=p.id GROUP BY x.emoji) g) AS reactions
    FROM run r JOIN mira_conversations c ON c.owner=r.owner AND c.deleted_at IS NULL AND c.archived_at IS NULL
    JOIN mira_message_replies p ON p.conversation_id=c.id
    JOIN mira_messages m ON m.id=p.message_id AND m.conversation_id=c.id
    LEFT JOIN LATERAL (SELECT value FROM jsonb_array_elements(m.parts) WHERE value->>'id'=p.id::text LIMIT 1) part ON true
    WHERE (c.id=r.conversation_id AND m.id<r.assistant_message_id AND p.id<r.assistant_message_id AND m.id<>r.user_message_id
           AND m.state<>'queued' AND (m.content<>'' OR jsonb_array_length(m.attachment_ids)>0)
           AND NOT EXISTS (SELECT 1 FROM mira_chat_inputs i WHERE i.id=m.id AND i.state='stopped'))
       OR (c.id<>r.conversation_id AND r.history AND c.settings->>'useHistory' IS DISTINCT FROM 'false'
           AND c.parent_run_id IS NULL
           AND m.state='completed' AND (p.completed OR part.value->'completed' IS DISTINCT FROM 'false'::jsonb))
)
