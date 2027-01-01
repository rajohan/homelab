-- Keep following the same work if answering a question starts another turn.
-- A different message in this conversation is never an answer to the call.
WITH RECURSIVE work(id, depth) AS (
    SELECT r.id, 0
    FROM mira_runs r
    JOIN mira_messages m ON m.id=r.user_message_id AND m.conversation_id=r.conversation_id
    WHERE r.owner=$1 AND r.conversation_id=$2 AND r.request_key=$1||':'||$3::uuid::text
      AND m.speech_id=$3 AND r.manual AND r.automation_id IS NULL
    UNION ALL
    SELECT next.id, w.depth+1
    FROM work w JOIN mira_runs previous ON previous.id=w.id
    JOIN mira_tool_receipts t ON t.run_id=w.id AND t.tool='mira_request_user_input' AND t.state='succeeded'
    LEFT JOIN mira_chat_inputs follow ON follow.request_key=$1||':'||t.id::text AND follow.owner=$1
      AND follow.conversation_id=$2 AND follow.state='continued'
    JOIN mira_runs next ON next.owner=$1 AND next.conversation_id=$2
      AND next.request_key=$1||':'||coalesce(follow.id,t.id)::text
      AND (follow.id IS NULL OR next.id=follow.run_id AND next.user_message_id=follow.id)
    WHERE w.depth<12 AND next.manual AND next.automation_id IS NULL AND next.id>w.id
      AND previous.state='completed' AND NOT previous.cancel_requested AND previous.approval_revoked_at IS NULL
), active AS (
    SELECT r.id,r.assistant_message_id,r.activity,
      CASE WHEN r.state='completed' AND EXISTS (
          SELECT FROM mira_chat_inputs i JOIN mira_tool_receipts t ON i.request_key=$1||':'||t.id::text
          WHERE t.run_id=r.id AND t.state='succeeded' AND t.tool='mira_request_user_input'
            AND i.owner=$1 AND i.conversation_id=$2 AND i.run_id=r.id AND i.state='pending'
      ) THEN 'queued' ELSE r.state END AS state,
      NOT r.cancel_requested AND r.approval_revoked_at IS NULL
      AND NOT EXISTS (SELECT FROM mira_runs newer WHERE newer.conversation_id=$2 AND newer.id>r.id)
      AND NOT EXISTS (
         SELECT FROM mira_chat_inputs i WHERE i.run_id=r.id
          AND NOT (i.state='continued' AND i.id=r.user_message_id)
          AND NOT EXISTS (SELECT FROM mira_tool_receipts t WHERE t.run_id=r.id
              AND t.tool='mira_request_user_input' AND t.state='succeeded'
              AND i.request_key=$1||':'||t.id::text AND i.state='delivered')
      ) AS current
    FROM work w JOIN mira_runs r ON r.id=w.id
    JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=$1
    WHERE c.deleted_at IS NULL AND c.archived_at IS NULL AND c.parent_run_id IS NULL
    ORDER BY w.depth DESC, w.id DESC LIMIT 1
), pending AS (
    SELECT t.id, t.input_hash, t.proposal, t.tool, t.run_id, t.created_at, count(*) OVER () AS total
