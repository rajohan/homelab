-- A model-written summary of the part of a conversation that a rebuilt provider thread
-- no longer restores message by message, and the last reply it covers.
ALTER TABLE mira_conversations
    ADD COLUMN summary text,
    ADD COLUMN summary_through uuid;
