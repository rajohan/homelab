-- Specialist agents: named profiles the operator writes. A conversation that is given
-- one runs with its instructions, and with its model unless the conversation picks one.
SET LOCAL lock_timeout = '15s';

CREATE TABLE mira_agents (
    id uuid NOT NULL,
    owner text NOT NULL,
    name text NOT NULL,
    role text NOT NULL,
    instructions text NOT NULL,
    model text,
    effort text,
    version integer DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT mira_agents_pkey PRIMARY KEY (id)
);

CREATE UNIQUE INDEX mira_agents_name ON mira_agents USING btree (owner, lower(name));
