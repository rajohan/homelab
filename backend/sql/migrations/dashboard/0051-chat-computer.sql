-- The local Windows app reports its pairing-specific preference. Existing
-- connections and manual grants must never be upgraded by the migration.
ALTER TABLE public.mira_computers
    ADD COLUMN chat_control boolean NOT NULL DEFAULT false;

ALTER TABLE public.mira_computer_access
    ADD COLUMN automatic boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT mira_computer_access_chat CHECK (
        NOT automatic OR (NOT keep_open AND mode='control' AND scope='displays')
    ),
    DROP CONSTRAINT mira_computer_access_duration,
    ADD CONSTRAINT mira_computer_access_duration CHECK (
        expires_at > created_at AND (keep_open OR expires_at <= created_at +
            CASE WHEN automatic THEN interval '8 hours' ELSE interval '5 minutes' END)
    );
