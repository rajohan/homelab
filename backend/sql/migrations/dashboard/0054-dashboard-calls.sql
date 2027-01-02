-- The executor and Dashboard already share run receipts. Each cross-service
-- operation gets a fresh, single-use bearer. Only its digest is stored.
CREATE TABLE mira_dashboard_calls (
    id uuid PRIMARY KEY,
    receipt_id uuid NOT NULL REFERENCES mira_tool_receipts(id) ON DELETE CASCADE,
    account_id uuid NOT NULL,
    credential_id uuid NOT NULL,
    operation text NOT NULL,
    issued_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    expires_at timestamptz NOT NULL DEFAULT clock_timestamp() + interval '75 seconds',
    ticket bytea,
    authority jsonb,
    state text NOT NULL DEFAULT 'issued'
        CHECK (state IN ('issued','accepted','completed','denied','failed','expired')),
    job_ids uuid[] NOT NULL DEFAULT '{}',
    CHECK ((ticket IS NOT NULL) = (state = 'issued')),
    CHECK ((authority IS NOT NULL) = (state = 'issued')),
    CHECK (octet_length(ticket) = 32),
    CHECK (cardinality(job_ids) <= 100)
);
CREATE UNIQUE INDEX mira_dashboard_ticket ON mira_dashboard_calls(ticket) WHERE ticket IS NOT NULL;
CREATE INDEX mira_dashboard_expiry ON mira_dashboard_calls(expires_at) WHERE ticket IS NOT NULL;
CREATE INDEX mira_dashboard_receipts ON mira_dashboard_calls(receipt_id, id DESC);
CREATE INDEX mira_dashboard_jobs ON mira_dashboard_calls USING gin(job_ids) WHERE job_ids <> '{}';
