-- How far the operator has read each of their conversations: the newest message, as the
-- transcript shows it, that they have seen. Completed messages from Mira or an agent
-- after it are unread. Existing conversations start read.
SET LOCAL lock_timeout = '15s';

ALTER TABLE mira_conversations ADD COLUMN read_through uuid;

UPDATE mira_conversations c SET read_through = (
    SELECT p.id FROM mira_message_replies p WHERE p.conversation_id = c.id
    ORDER BY p.id DESC LIMIT 1);
