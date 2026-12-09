-- A conversation Mira opened to give an agent an assignment names the run that asked.
-- It stays out of the conversation list and its runs may only read.
SET LOCAL lock_timeout = '15s';

ALTER TABLE mira_conversations ADD COLUMN parent_run_id uuid;

CREATE INDEX mira_conversations_parent_run ON mira_conversations USING btree (parent_run_id)
    WHERE parent_run_id IS NOT NULL;
