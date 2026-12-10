-- The models work tries in order when its own model cannot run it: chosen for all work
-- in Mira's settings, and for one automation, task or agent. A conversation keeps its own
-- list in its settings as fallbackModels. An empty list uses the next one that applies,
-- ending with the list from Mira's settings.
SET LOCAL lock_timeout = '15s';

ALTER TABLE mira_runtime_status
    ADD COLUMN fallback_models jsonb DEFAULT '[]'::jsonb NOT NULL,
    ADD CONSTRAINT mira_runtime_status_fallback_models CHECK
        (jsonb_typeof(fallback_models) = 'array' AND jsonb_array_length(fallback_models) <= 3);
ALTER TABLE mira_automations
    ADD COLUMN fallback_models jsonb DEFAULT '[]'::jsonb NOT NULL,
    ADD CONSTRAINT mira_automations_fallback_models CHECK
        (jsonb_typeof(fallback_models) = 'array' AND jsonb_array_length(fallback_models) <= 3);
ALTER TABLE mira_tasks
    ADD COLUMN fallback_models jsonb DEFAULT '[]'::jsonb NOT NULL,
    ADD CONSTRAINT mira_tasks_fallback_models CHECK
        (jsonb_typeof(fallback_models) = 'array' AND jsonb_array_length(fallback_models) <= 3);
ALTER TABLE mira_agents
    ADD COLUMN fallback_models jsonb DEFAULT '[]'::jsonb NOT NULL,
    ADD CONSTRAINT mira_agents_fallback_models CHECK
        (jsonb_typeof(fallback_models) = 'array' AND jsonb_array_length(fallback_models) <= 3);
