-- A regular private conversation can continue earlier manual work. Other
-- principals can only continue their own run. Never mix in a partner's
-- separate calls, scheduled work, or a delegated conversation's evidence.
SELECT t.id, t.tool, t.state, t.command_record,
       to_char(t.finished_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS at
FROM mira_tool_receipts t
JOIN mira_runs r ON r.id = t.run_id
JOIN mira_conversations c ON c.id = r.conversation_id AND c.owner = r.owner
JOIN mira_runs me ON me.id = $3 AND me.owner = c.owner AND me.conversation_id = c.id
WHERE c.owner = $1 AND c.id = $2 AND c.deleted_at IS NULL AND c.archived_at IS NULL
  AND me.state = 'running' AND NOT me.cancel_requested
  AND me.lease_token = $8 AND me.lease_expires_at > clock_timestamp()
  AND (r.id = me.id OR (
      $4 AND r.id < me.id AND r.manual AND r.automation_id IS NULL
      AND c.parent_run_id IS NULL AND c.channel_id IS NULL AND r.task_id IS NULL
      AND r.ceiling_conversation_id IS NULL AND NOT r.task_resumed AND NOT r.task_auto_started
      AND NOT EXISTS (SELECT FROM mira_calendar_events e
                      WHERE e.owner = r.owner AND e.mira_reminder_run_id = r.id)
      AND NOT EXISTS (SELECT FROM mira_event_deliveries d WHERE d.run_id = r.id)
  ))
  AND t.tool <> 'mira_work_results' AND t.call_id NOT LIKE 'partner:%'
  AND t.state IN ('succeeded', 'failed', 'rejected', 'unknown') AND t.finished_at IS NOT NULL
  AND ($5::uuid IS NULL OR t.id < $5)
  AND ($6::uuid IS NULL OR t.id = $6)
ORDER BY t.id DESC LIMIT $7
