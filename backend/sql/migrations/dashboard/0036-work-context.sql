-- Store agent handoffs separately from the operator's own text. A follow-up
-- records only the public review excerpt the operator explicitly selected.
ALTER TABLE public.mira_messages
    ADD COLUMN work_context jsonb
    CHECK (work_context IS NULL OR
           (role = 'user' AND jsonb_typeof(work_context) = 'object'));
