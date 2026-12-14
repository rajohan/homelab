-- Both the queue and the run row can take time to lock. Test the lease
-- after the row lock, even if this transaction began before expiry.
WITH locked AS MATERIALIZED (
    SELECT id, cancel_requested, lease_expires_at, attempt, attempt_limit,
           retry_safe, action, payload
    FROM job_runs
    WHERE id=$1 AND state='running' AND lease_token=$2
    FOR UPDATE
), owned AS (
    SELECT * FROM locked WHERE lease_expires_at > clock_timestamp()
)
