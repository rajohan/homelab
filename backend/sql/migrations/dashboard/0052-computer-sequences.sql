-- Preserve only the action count after the one-use payload has been claimed.
ALTER TABLE public.mira_computer_commands
    ADD COLUMN step_count smallint,
    DROP CONSTRAINT mira_computer_commands_action,
    ADD CONSTRAINT mira_computer_commands_action CHECK (
        (action = 'sequence' AND step_count IS NOT NULL AND step_count BETWEEN 1 AND 6)
        OR (step_count IS NULL AND action IN (
            'observe', 'click', 'click_element', 'type', 'move', 'double_click',
            'right_click', 'scroll', 'drag', 'press', 'point', 'highlight'
        ))
    );
