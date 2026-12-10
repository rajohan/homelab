-- The emoji reactions given to the messages of a conversation by the operator, Mira and
-- the agents. Each reacts to a reply, as the transcript shows it, at most once with each
-- emoji. Only an agent's reaction names its agent.
SET LOCAL lock_timeout = '15s';

CREATE TABLE mira_message_reactions (
    id uuid NOT NULL,
    conversation_id uuid NOT NULL,
    message_id uuid NOT NULL,
    reply_id uuid NOT NULL,
    reactor text NOT NULL,
    agent_id uuid,
    emoji text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT mira_message_reactions_pkey PRIMARY KEY (id),
    CONSTRAINT mira_message_reactions_reactor CHECK (reactor IN ('operator', 'mira', 'agent')),
    CONSTRAINT mira_message_reactions_agent CHECK ((reactor = 'agent') = (agent_id IS NOT NULL)),
    CONSTRAINT mira_message_reactions_emoji CHECK (length(emoji) BETWEEN 1 AND 16),
    CONSTRAINT mira_message_reactions_conversation_id_fkey FOREIGN KEY (conversation_id) REFERENCES mira_conversations(id),
    CONSTRAINT mira_message_reactions_message_id_fkey FOREIGN KEY (message_id) REFERENCES mira_messages(id) ON DELETE CASCADE,
    CONSTRAINT mira_message_reactions_agent_id_fkey FOREIGN KEY (agent_id) REFERENCES mira_agents(id) ON DELETE CASCADE
);

CREATE UNIQUE INDEX mira_message_reactions_once ON mira_message_reactions
    USING btree (message_id, reply_id, reactor, agent_id, emoji) NULLS NOT DISTINCT;
CREATE INDEX mira_message_reactions_conversation ON mira_message_reactions
    USING btree (conversation_id, created_at);
CREATE INDEX mira_message_reactions_agent ON mira_message_reactions
    USING btree (agent_id) WHERE agent_id IS NOT NULL;
