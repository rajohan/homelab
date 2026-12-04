CREATE TABLE homelab_event_heads (
    owner text NOT NULL,
    stream text NOT NULL,
    position bigint NOT NULL,
    PRIMARY KEY (owner, stream)
);

CREATE TABLE homelab_domain_events (
    id uuid PRIMARY KEY,
    owner text NOT NULL,
    stream text NOT NULL,
    position bigint NOT NULL,
    kind text NOT NULL,
    subject text NOT NULL,
    occurred_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (owner, stream, position)
);
CREATE INDEX homelab_domain_events_owner_time ON homelab_domain_events (owner, occurred_at, id);
CREATE INDEX homelab_domain_events_retention ON homelab_domain_events (occurred_at, id);

CREATE TABLE homelab_event_webhooks (
    id text PRIMARY KEY,
    account_id uuid NOT NULL REFERENCES automation_accounts ON DELETE CASCADE,
    credential_id uuid NOT NULL REFERENCES automation_credentials ON DELETE CASCADE,
    owner text NOT NULL,
    stream text NOT NULL,
    url text NOT NULL,
    sealed_secret text NOT NULL,
    position bigint NOT NULL CHECK (position >= 0),
    expires_at timestamptz NOT NULL,
    next_attempt timestamptz NOT NULL DEFAULT now(),
    failures integer NOT NULL DEFAULT 0,
    lease uuid
);
CREATE INDEX homelab_event_webhook_due ON homelab_event_webhooks (next_attempt);
