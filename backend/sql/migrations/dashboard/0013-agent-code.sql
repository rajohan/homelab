-- Whether an assignment delegated to the agent may edit in the asking run's code
-- workspace. It is a consent of its own, apart from changing the operator's records.
ALTER TABLE mira_agents ADD COLUMN may_edit_code boolean DEFAULT false NOT NULL;
