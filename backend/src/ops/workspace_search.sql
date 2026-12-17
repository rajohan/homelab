-- Search names, never messages, log contents or job payloads. Limit each
-- category independently so a noisy service cannot crowd out a named task.
WITH needle AS (SELECT lower($2::text) AS q),
recent AS (
    SELECT id, label, action, state FROM job_runs ORDER BY id DESC LIMIT 2000
)
(SELECT 'task' AS kind, task_number::text AS key, title, status AS detail
 FROM mira_tasks, needle
 WHERE owner = $1 AND deleted_at IS NULL AND
   (task_number::text = ltrim(q,'#') OR strpos(lower(title),q)>0)
 ORDER BY (task_number::text = ltrim(q,'#')) DESC, updated_at DESC, id DESC LIMIT 6)
UNION ALL
(SELECT 'report', id::text, title, kind
 FROM mira_reports, needle
 WHERE owner=$1 AND deleted_at IS NULL AND archived_at IS NULL AND strpos(lower(title),q)>0
 ORDER BY created_at DESC,id DESC LIMIT 5)
UNION ALL
(SELECT 'chat', id::text, title, ''
 FROM mira_conversations, needle
 WHERE owner=$1 AND parent_run_id IS NULL AND deleted_at IS NULL AND archived_at IS NULL AND strpos(lower(title),q)>0
 ORDER BY updated_at DESC,id DESC LIMIT 5)
UNION ALL
(SELECT 'incident', id::text, name, state
 FROM operational_incidents, needle
 WHERE strpos(lower(concat_ws(' ',name,host,service)),q)>0 OR id::text=q
 ORDER BY (state='active') DESC, started_at DESC, id DESC LIMIT 5)
UNION ALL
(SELECT 'job', id::text, label, state
 FROM recent, needle
 WHERE strpos(lower(concat_ws(' ',label,action)),q)>0 OR id::text=q
 ORDER BY id DESC LIMIT 5)
