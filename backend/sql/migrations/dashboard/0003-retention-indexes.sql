-- Retention reads both tables in full every hour without these. The builds block writes to
-- one table at a time, for about five seconds and one second at 13 and 3 million rows.
SET LOCAL lock_timeout = '15s';

CREATE INDEX operation_audit_created ON operation_audit USING btree (created_at);

CREATE INDEX job_runs_finished ON job_runs USING btree (finished_at)
    WHERE state IN ('succeeded', 'failed', 'timed_out', 'cancelled');
