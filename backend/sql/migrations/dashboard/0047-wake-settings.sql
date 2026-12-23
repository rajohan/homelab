-- Existing reminders inherit Mira, including the fallback chosen at run time.
ALTER TABLE public.mira_calendar_events
    ADD COLUMN mira_reminder_settings jsonb,
    ADD CONSTRAINT mira_calendar_wake_settings CHECK (
        mira_reminder_settings IS NULL OR
        (mira_reminder_at IS NOT NULL AND jsonb_typeof(mira_reminder_settings) = 'object')
    );
