-- Retire the instructions for the removed review workflow. Match the
-- original writer's state and exact wording. Keep the outcome and evidence.
UPDATE public.mira_runs AS r
SET message = wording.current_text
FROM (VALUES
    ('The executor disconnected. Review this run before continuing; actions were not replayed.',
     'Mira disconnected before the run finished.'),
    ('An action outcome needs review before continuing.',
     'One or more actions have an unknown outcome.'),
    ('The reply could not be verified. Review this run before continuing; actions were not replayed.',
     'Mira could not confirm the final reply.')
) AS wording(old_text, current_text)
WHERE r.state = 'needs_attention' AND r.message = wording.old_text;

UPDATE public.mira_tool_receipts
SET message = 'Mira could not confirm the outcome of this action.'
WHERE state = 'unknown' AND NOT read_only
  AND message = 'The tool receipt was not completed. Review before continuing.';
