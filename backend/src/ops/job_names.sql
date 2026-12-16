-- A no-match search must not visit every retained run. Seek to the next
-- distinct job identity in job_runs_search, skipping its repeated runs.
WITH RECURSIVE names AS (
    (SELECT label, action, requested_by FROM job_runs
     ORDER BY label, action, requested_by LIMIT 1)
    UNION ALL
    SELECT next.* FROM names n CROSS JOIN LATERAL (
        SELECT label, action, requested_by FROM job_runs
        WHERE (label, action, requested_by) > (n.label, n.action, n.requested_by)
        ORDER BY label, action, requested_by LIMIT 1
    ) next
)
SELECT 1 FROM names WHERE
