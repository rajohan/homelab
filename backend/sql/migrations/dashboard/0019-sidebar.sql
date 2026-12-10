-- An agent's optional title and picture. A picture without a colour or icon takes the
-- automatic one. Folders are removed: a conversation is a channel's thread, an agent's,
-- or Mira's own.
SET LOCAL lock_timeout = '15s';

ALTER TABLE mira_agents ADD COLUMN title text;
ALTER TABLE mira_agents ADD COLUMN color text;
ALTER TABLE mira_agents ADD COLUMN icon text;

DROP INDEX mira_conversations_folder;
ALTER TABLE mira_conversations DROP CONSTRAINT mira_conversations_folder_id_fkey;
ALTER TABLE mira_conversations DROP COLUMN folder_id;
DROP TABLE mira_folders;
