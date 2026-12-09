-- The agents a message addresses after the first: each answers the same message in a
-- turn of its own, once the turn before it has ended.
SET LOCAL lock_timeout = '15s';

CREATE TABLE mira_addressees (
    id uuid NOT NULL,
    owner text NOT NULL,
    conversation_id uuid NOT NULL,
    message_id uuid NOT NULL,
    agent uuid,
    "position" integer NOT NULL,
    source_computer text,
    state text DEFAULT 'pending' NOT NULL,
    run_id uuid,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT mira_addressees_pkey PRIMARY KEY (id),
    CONSTRAINT mira_addressees_state CHECK (state IN ('pending', 'started', 'stopped')),
    CONSTRAINT mira_addressees_conversation_id_fkey FOREIGN KEY (conversation_id) REFERENCES mira_conversations(id),
    CONSTRAINT mira_addressees_message_id_fkey FOREIGN KEY (message_id) REFERENCES mira_messages(id)
);

CREATE INDEX mira_addressees_pending ON mira_addressees USING btree (conversation_id, message_id, "position") WHERE state = 'pending';
