-- A message one agent wrote to another in the same conversation carries its writer,
-- and its queue entry is kept apart from the operator's guidance to a running turn.
ALTER TABLE mira_messages ADD COLUMN sender text;
ALTER TABLE mira_chat_inputs ADD COLUMN handoff boolean DEFAULT false NOT NULL;
