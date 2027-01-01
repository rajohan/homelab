-- Keep each one-use command identifiable without retaining its payload.
ALTER TABLE public.mira_computer_commands
    DROP CONSTRAINT mira_computer_commands_action,
    ADD CONSTRAINT mira_computer_commands_action CHECK (action IN (
        'observe', 'click', 'click_element', 'type', 'move', 'double_click',
        'right_click', 'scroll', 'drag', 'press', 'point', 'highlight'
    ));
