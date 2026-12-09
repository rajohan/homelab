-- Channels: named groups of specialist agents with a leader, whose conversations are
-- the channel's threads. Folders: the operator's own grouping of conversations.
SET LOCAL lock_timeout = '15s';

CREATE TABLE mira_folders (
    id uuid NOT NULL,
    owner text NOT NULL,
    name text NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT mira_folders_pkey PRIMARY KEY (id)
);

CREATE UNIQUE INDEX mira_folders_name ON mira_folders USING btree (owner, lower(name));

CREATE TABLE mira_channels (
    id uuid NOT NULL,
    owner text NOT NULL,
    name text NOT NULL,
    purpose text NOT NULL,
    leader uuid,
    version integer DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT mira_channels_pkey PRIMARY KEY (id),
    CONSTRAINT mira_channels_leader_fkey FOREIGN KEY (leader) REFERENCES mira_agents(id) ON DELETE SET NULL
);

CREATE UNIQUE INDEX mira_channels_name ON mira_channels USING btree (owner, lower(name));

CREATE TABLE mira_channel_members (
    channel_id uuid NOT NULL,
    agent_id uuid NOT NULL,
    CONSTRAINT mira_channel_members_pkey PRIMARY KEY (channel_id, agent_id),
    CONSTRAINT mira_channel_members_channel_id_fkey FOREIGN KEY (channel_id) REFERENCES mira_channels(id) ON DELETE CASCADE,
    CONSTRAINT mira_channel_members_agent_id_fkey FOREIGN KEY (agent_id) REFERENCES mira_agents(id) ON DELETE CASCADE
);

CREATE INDEX mira_channel_members_agent ON mira_channel_members USING btree (agent_id);

ALTER TABLE mira_conversations ADD COLUMN channel_id uuid;
ALTER TABLE mira_conversations ADD COLUMN folder_id uuid;
ALTER TABLE mira_conversations ADD CONSTRAINT mira_conversations_channel_id_fkey FOREIGN KEY (channel_id) REFERENCES mira_channels(id) ON DELETE SET NULL;
ALTER TABLE mira_conversations ADD CONSTRAINT mira_conversations_folder_id_fkey FOREIGN KEY (folder_id) REFERENCES mira_folders(id) ON DELETE SET NULL;

CREATE INDEX mira_conversations_channel ON mira_conversations USING btree (channel_id) WHERE channel_id IS NOT NULL;
CREATE INDEX mira_conversations_folder ON mira_conversations USING btree (folder_id) WHERE folder_id IS NOT NULL;
