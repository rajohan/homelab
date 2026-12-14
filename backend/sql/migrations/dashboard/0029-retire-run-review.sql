-- Conversation settings select the requested model. Run settings and usage
-- record the actual selection. The old provider-thread cache is never read.
ALTER TABLE public.mira_conversations DROP COLUMN model;

-- Task recovery now follows the original request and tool receipts.
-- Remove only the retired review markers, leaving task and run history intact.
DROP TABLE public.mira_task_run_reviews;
ALTER TABLE public.mira_runs
    DROP COLUMN reviewed_run_id,
    DROP COLUMN followup_resolution;
