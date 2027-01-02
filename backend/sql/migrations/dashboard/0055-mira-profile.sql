-- A missing row follows the existing executor connection. A saved profile,
-- even when paused, is authoritative and has no external API credential.
CREATE TABLE mira_dashboard_profiles (
    owner text PRIMARY KEY,
    id uuid NOT NULL UNIQUE,
    generation uuid NOT NULL UNIQUE,
    version integer NOT NULL CHECK (version > 0),
    enabled boolean NOT NULL,
    capabilities jsonb NOT NULL CHECK (jsonb_typeof(capabilities) = 'array'),
    updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
