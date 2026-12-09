-- The tokens a run's conversation holds and the model's context window, as the runtime
-- last reported them. The chat shows how full the context is from the latest run.
SET LOCAL lock_timeout = '15s';

ALTER TABLE mira_runs ADD COLUMN usage jsonb;
