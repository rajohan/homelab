-- A delegated assignment runs on its own and its answer is reported once to the
-- conversation that asked. Assignments nest up to three deep. Codex's own subagents are
-- gone, with the tables that recorded them, which production had left empty.
SET LOCAL lock_timeout = '15s';

ALTER TABLE mira_conversations ADD COLUMN depth smallint DEFAULT 0 NOT NULL;
ALTER TABLE mira_conversations ADD COLUMN reported_at timestamp with time zone;
-- Every earlier assignment was answered within the run that asked.
UPDATE mira_conversations SET depth = 1, reported_at = created_at WHERE parent_run_id IS NOT NULL;
ALTER TABLE mira_conversations ADD CONSTRAINT mira_conversations_depth
    CHECK (depth BETWEEN 0 AND 3 AND (depth = 0) = (parent_run_id IS NULL));

CREATE INDEX mira_conversations_unreported ON mira_conversations USING btree (parent_run_id)
    WHERE parent_run_id IS NOT NULL AND reported_at IS NULL;

-- An answer reported after the asking turn ended starts the conversation's next turn. The
-- answer is not the operator's, so that turn works within the assignment's permissions.
ALTER TABLE mira_chat_inputs ADD COLUMN ceiling_conversation_id uuid;
ALTER TABLE mira_runs ADD COLUMN ceiling_conversation_id uuid;

-- The pane that showed Codex's subagents shows delegated work now.
UPDATE mira_runs SET workspace_request = jsonb_set(workspace_request, '{tab}', '"assignments"')
    WHERE workspace_request->>'tab' = 'subagents';

DROP TABLE mira_subagent_messages;
DROP TABLE mira_subagents;
ALTER TABLE mira_tool_receipts DROP COLUMN agent_thread_id;
