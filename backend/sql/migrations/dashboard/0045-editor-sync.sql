-- One code-server, one explicitly selected source. No profile history.
CREATE TABLE public.mira_editor_sync (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    owner text NOT NULL,
    computer_id uuid REFERENCES public.mira_computers(id) ON DELETE SET NULL,
    activation uuid NOT NULL,
    revision uuid NOT NULL,
    connection_id uuid,
    profile jsonb CHECK (jsonb_typeof(profile) = 'object' AND octet_length(profile::text) <= 196608),
    decisions jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(decisions) = 'object' AND octet_length(decisions::text) <= 131072),
    issue text CHECK (issue IN ('missing', 'unreadable')),
    report jsonb CHECK (jsonb_typeof(report) = 'object'),
    next_attempt_at timestamp with time zone,
    applied_at timestamp with time zone,
    captured_at timestamp with time zone,
    failed boolean NOT NULL DEFAULT false,
    restore_target uuid REFERENCES public.mira_computers(id) ON DELETE SET NULL,
    restore_digest text,
    restore_state text CHECK (restore_state IN ('pending', 'running', 'restored', 'partial', 'missing', 'failed')),
    restore_until timestamp with time zone,
    CHECK (computer_id IS NULL OR restore_target IS NULL)
);
