(a.work_run_id IS NOT NULL OR a.work_job_id IS NOT NULL)
AND a.deleted_at IS NULL AND a.ready_at <= (now() - interval '7 days')
AND NOT EXISTS (
    SELECT 1 FROM mira_runs r WHERE r.id=a.work_run_id AND r.owner=a.owner
    AND (r.state IN ('queued','running') OR r.finished_at IS NULL OR r.finished_at > (now() - interval '7 days'))
)
AND NOT EXISTS (
    SELECT 1 FROM mira_daytona_jobs j WHERE j.owner=a.owner
    AND (j.id=a.work_job_id OR j.content->'inputs' @> jsonb_build_array(jsonb_build_object('id',a.id::text)))
    AND (j.state IN ('draft','queued','running') OR j.cleanup='pending' OR j.updated_at > (now() - interval '7 days'))
)
AND NOT EXISTS (
    SELECT 1 FROM mira_code_publications p WHERE p.owner=a.owner AND p.content->'edits'->>'id'=a.id::text
    AND (p.state IN ('draft','queued','publishing','needs_attention') OR p.updated_at > (now() - interval '7 days'))
)
AND NOT EXISTS (
    SELECT 1 FROM mira_publications p WHERE p.owner=a.owner
    AND p.content->'files' @> jsonb_build_array(jsonb_build_object('id',a.id::text))
    AND (p.state IN ('draft','queued','publishing','needs_attention') OR p.updated_at > (now() - interval '7 days'))
)
AND NOT EXISTS (
    SELECT 1 FROM mira_mail_drafts m WHERE m.owner=a.owner
    AND m.content->'attachments' @> jsonb_build_array(jsonb_build_object('id',a.id::text))
    AND (m.state IN ('draft','queued','sending','needs_attention') OR m.updated_at > (now() - interval '7 days'))
)
