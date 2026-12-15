-- A note on one unfinished step belongs only to that run and that step.
-- Ordinary follow-ups and assignments keep their existing delivery rules.
ALTER TABLE public.mira_chat_inputs
    ADD COLUMN step_number smallint,
    ADD COLUMN step_label text,
    ADD CONSTRAINT mira_chat_inputs_step CHECK (
        (step_number IS NULL AND step_label IS NULL)
        OR (NOT handoff AND step_number IS NOT NULL AND step_number BETWEEN 1 AND 32
            AND step_label IS NOT NULL AND length(step_label) BETWEEN 1 AND 240)
    );
