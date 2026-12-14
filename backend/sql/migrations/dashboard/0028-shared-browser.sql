-- Operator commands may share the browser with Mira. Direct navigation
-- and input still require a handover. Keep the idle and payload checks.
ALTER TABLE public.mira_browser_consoles
    DROP CONSTRAINT mira_browser_console_state,
    ADD CONSTRAINT mira_browser_console_state CHECK (
        (state = 'idle' AND payload IS NULL AND method IS NULL AND expires_at IS NULL)
        OR (
            state IN ('queued', 'claimed')
            AND command_id IS NOT NULL
            AND method IS NOT NULL
            AND (
                method IN ('observe', 'tabs', 'upload', 'download')
                OR (controller = 'human' AND method IN ('navigate', 'act'))
            )
            AND expires_at IS NOT NULL
            AND ((state = 'queued' AND payload IS NOT NULL)
                OR (state = 'claimed' AND payload IS NULL))
        )
    );
