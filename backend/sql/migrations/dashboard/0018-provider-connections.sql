-- Every provider account the executor runs on, each with its own connection state, in
-- place of the ChatGPT state alone. The executor writes it again at its next heartbeat.
ALTER TABLE mira_runtime_status
    DROP COLUMN chatgpt,
    ADD COLUMN providers jsonb DEFAULT '[]'::jsonb NOT NULL;
