-- Whether an assignment delegated to the agent may change the operator's records.
ALTER TABLE mira_agents ADD COLUMN may_change boolean DEFAULT false NOT NULL;
