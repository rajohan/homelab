-- A retry starts with a later operator message. An answer/approval can steer the
-- same run, but that generated continuation is not a new request to restart, and
-- neither is a message an agent passed on.
WITH inputs AS (
    SELECT m.created_at, r.request_key FROM mira_runs r
    JOIN mira_messages m ON m.id=r.user_message_id
    WHERE r.id=$5 AND r.owner=$1 AND r.manual AND r.automation_id IS NULL AND NOT r.task_resumed
        AND m.sender IS NULL
    UNION ALL
    SELECT m.created_at, i.request_key FROM mira_chat_inputs i
    JOIN mira_messages m ON m.id=i.id
    WHERE i.owner=$1 AND i.run_id=$5 AND i.state IN ('delivered','continued')
        AND NOT i.handoff AND m.sender IS NULL
), operator_input AS (
    SELECT max(i.created_at) AS sent FROM inputs i
    WHERE starts_with(i.request_key,$1||':')
      AND NOT EXISTS (SELECT FROM mira_runs r JOIN mira_tool_receipts t ON t.run_id=r.id
          WHERE r.conversation_id=$2 AND r.owner=$1 AND i.request_key=$1||':'||t.id::text)
)
SELECT t.id FROM mira_tool_receipts t
JOIN mira_runs r ON r.id=t.run_id
CROSS JOIN operator_input i
LEFT JOIN job_runs j ON t.state='approved' AND t.proposal->>'channel'='job' AND j.id=(t.proposal->>'jobId')::uuid
LEFT JOIN operation_snapshots s ON t.state='approved' AND s.key='maintenance.proxmox.run:'||t.id::text
WHERE r.owner=$1 AND r.conversation_id=$2 AND t.tool=$3 AND t.input_hash=$4 AND (
    (t.state='awaiting_approval' AND t.created_at>clock_timestamp()-interval '24 hours'
        AND r.state IN ('running','completed') AND NOT r.cancel_requested
        AND r.approval_revoked_at::text IS NOT DISTINCT FROM t.proposal->>'permissionEpoch')
    OR (t.state='rejected' AND NOT coalesce(i.sent>t.finished_at,false))
    OR (t.state='approved' AND NOT coalesce(
        (j.state IN ('failed','cancelled','succeeded') AND j.finished_at<i.sent AND j.finished_at<$6::text::timestamptz)
        OR (s.value->>'phase' IN ('refused','verified') AND s.captured_at<i.sent AND s.captured_at<$6::text::timestamptz), false))
)
LIMIT 1
