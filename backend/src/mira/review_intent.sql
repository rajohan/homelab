-- One consistent snapshot. Only the operator's own messages in this run can
-- authorize an action. Prior conversation can resolve a reference, never grant
-- permission. A queued message has not reached the model that requested the action.
WITH active AS (
    SELECT c.id AS chat, c.version, r.id AS run, r.owner, m.created_at, m.id AS root,
           coalesce(r.effective_settings->>'provider','') AS provider,
           coalesce(r.effective_settings->>'model','') AS model, t.input_hash, r.approval_revoked_at::text AS epoch
    FROM mira_runs r
    JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
    JOIN mira_messages m ON m.id=r.user_message_id AND m.conversation_id=c.id
    JOIN mira_tool_receipts t ON t.run_id=r.id
    WHERE r.id=$1 AND r.owner=$2 AND t.id=$3 AND t.tool=$4 AND t.state='running'
      AND t.command_record IS NULL AND t.proposal IS NULL
      AND NOT EXISTS (
          SELECT FROM mira_tool_receipts d
          WHERE d.run_id=r.id AND d.tool=t.tool AND d.state='rejected'
            AND d.proposal->>'declinedInput'=t.input_hash
            AND NOT EXISTS (
                SELECT FROM mira_chat_inputs i
                JOIN mira_messages next ON next.id=i.id AND next.conversation_id=c.id
                WHERE i.run_id=r.id AND i.owner=r.owner AND i.conversation_id=c.id
                  AND i.state='delivered' AND NOT i.handoff AND next.created_at>d.finished_at
                  AND next.role='user' AND next.sender IS NULL AND next.speech_id IS NULL AND next.state='completed'
            )
      )
      AND r.manual AND r.automation_id IS NULL
      -- A task-linked call must be able to open the same one-use decision.
      AND (r.task_id IS NULL OR m.speech_id IS NOT NULL)
      AND r.state='running' AND NOT r.cancel_requested AND r.lease_token=$5
      AND r.lease_expires_at>clock_timestamp() AND c.deleted_at IS NULL AND c.archived_at IS NULL
      AND m.role='user' AND m.sender IS NULL AND m.state='completed'
      AND NOT EXISTS (SELECT FROM mira_chat_inputs i
          WHERE i.conversation_id=c.id AND i.state IN ('pending','sending'))
), recent AS (
    SELECT m.id,m.created_at,false AS current_request
    FROM active a JOIN mira_messages m ON m.conversation_id=a.chat
    WHERE (m.created_at,m.id)<(a.created_at,a.root) AND m.state='completed'
      AND m.sender IS NULL AND m.work_context IS NULL AND m.speech_id IS NULL
    ORDER BY m.created_at DESC,m.id DESC LIMIT 6
), requested AS (
    SELECT root AS id,created_at,true AS current_request FROM active
    UNION ALL
    SELECT m.id,m.created_at,true
    FROM active a JOIN mira_chat_inputs i ON i.run_id=a.run AND i.owner=a.owner
    JOIN mira_messages m ON m.id=i.id AND m.conversation_id=a.chat
    WHERE i.conversation_id=a.chat AND i.state='delivered' AND NOT i.handoff
      AND m.id<>a.root AND m.speech_id IS NULL AND m.role='user' AND m.sender IS NULL AND m.state='completed'
    ORDER BY created_at DESC,id DESC LIMIT 21
)
SELECT a.version,a.provider,a.model,a.input_hash,a.epoch,
       (SELECT jsonb_agg(jsonb_build_object(
           'current',s.current_request,'role',m.role,
           'text',CASE WHEN length(m.content)<=CASE WHEN s.current_request THEN 16000 ELSE 3000 END THEN m.content END,
           'parts',CASE WHEN m.role='user' AND jsonb_array_length(m.parts) BETWEEN 1 AND 40 THEN m.parts END,
           'structured',m.role='user' AND m.parts<>'[]'::jsonb,
           'root',m.id=a.root
       ) ORDER BY s.created_at,s.id)
        FROM (SELECT * FROM recent UNION ALL SELECT * FROM requested) s
        JOIN mira_messages m ON m.id=s.id) AS context
FROM active a
