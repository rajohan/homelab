-- Apply text matching only to distinct job identities. Each recursive
-- step skips the repeated runs for one identity via job_runs_search.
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
SELECT label, action, requested_by FROM names
WHERE strpos(lower(concat_ws(' ', label, action, replace(requested_by,'human:', 'User: '))), lower(
