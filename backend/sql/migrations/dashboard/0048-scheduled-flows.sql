-- A flow belongs to the automation regardless of which trigger launches it.
-- Move existing pins verbatim. Never substitute a newer flow revision.
ALTER TABLE public.mira_automations
    ADD COLUMN flow jsonb,
    ADD CONSTRAINT mira_automations_flow CHECK (
        flow IS NULL OR (jsonb_typeof(flow) = 'object' AND flow ? 'id' AND flow ? 'version')
    );

UPDATE public.mira_automations
SET flow = schedule #> '{conditions,flow}',
    schedule = schedule #- '{conditions,flow}'
WHERE jsonb_typeof(schedule #> '{conditions,flow}') = 'object';
