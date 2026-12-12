-- An account may now have several browser sessions at once, one for each conversation.
-- The number is limited where a session is admitted.
SET LOCAL lock_timeout = '15s';

DROP INDEX mira_browser_access_owner;

CREATE UNIQUE INDEX mira_browser_access_conversation ON mira_browser_access USING btree (owner, conversation_id) WHERE (state <> 'closed'::text);
