-- Only safe titles, actor categories and recorded state leave the server.
-- Use the timestamp of a completion so long-running work crosses a visit
-- boundary exactly when the worker or the agent reports its outcome.
WITH changes AS NOT MATERIALIZED (
    SELECT j.finished_at AS at,'job' AS kind,j.id,j.label AS title,
        CASE WHEN j.requested_by='human:'||$1 THEN 'You'
             WHEN j.requested_by='system:scheduler' THEN 'Scheduler'
             WHEN j.requested_by='system:automatic-updates' THEN 'Automatic updates'
             WHEN j.requested_by='system:updates' THEN 'Maintenance'
             WHEN j.requested_by LIKE 'automation:%' THEN 'Automation'
             WHEN j.requested_by LIKE 'human:%' THEN 'Operator'
             ELSE 'Worker' END AS actor,
        j.action AS reason,
        CASE WHEN j.state='succeeded' AND j.results @? '$[*].warnings[*]' THEN 'incomplete'
             WHEN j.state='succeeded' AND j.action='backups.control' THEN 'confirmed'
             ELSE j.state END AS outcome,
        j.requested_by NOT LIKE 'human:%' AS automatic
      FROM job_runs j
      WHERE j.state IN ('succeeded','failed','timed_out','cancelled')
        AND (j.state<>'succeeded' OR j.requested_by<>'system:scheduler'
            OR j.results @? '$[*].warnings[*]'
          OR (j.action NOT LIKE 'maintenance.inspect.%' AND j.action NOT LIKE 'updates.restart.%'
             AND j.action NOT IN ('infrastructure.metrics','backups.status','monitoring.alerts',
               'monitoring.rules','backups.catalog','applications.discover','system.retention','updates.automatic','updates.check','updates.releases')))
    UNION ALL
    SELECT r.finished_at,'agent',r.id,coalesce(t.title,a.title,c.title),
           coalesce(g.name,CASE WHEN r.settings->>'agent' IS NOT NULL THEN 'Former specialist'
             WHEN c.parent_run_id IS NOT NULL THEN 'Helper' ELSE 'Mira' END),
           CASE WHEN a.id IS NOT NULL THEN 'Automation'
                WHEN c.parent_run_id IS NOT NULL THEN 'Assignment'
                WHEN r.task_auto_started OR r.task_resumed THEN 'Automatic task'
                WHEN t.id IS NOT NULL THEN 'Task' ELSE 'Chat' END,
           r.state,NOT r.manual OR r.task_auto_started OR r.task_resumed
      FROM mira_runs r
      JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
      LEFT JOIN mira_automations a ON a.id=r.automation_id AND a.owner=r.owner
      LEFT JOIN mira_tasks t ON t.id=r.task_id AND t.owner=r.owner
      LEFT JOIN mira_agents g ON g.id::text=r.settings->>'agent' AND g.owner=r.owner
      WHERE r.owner=$1 AND c.archived_at IS NULL AND c.deleted_at IS NULL
        AND t.deleted_at IS NULL AND a.deleted_at IS NULL AND r.finished_at IS NOT NULL
    UNION ALL
    SELECT i.started_at,'opened',i.id,i.name,'Monitoring',
           concat_ws(' · ',i.host,i.service),'opened',false FROM operational_incidents i
    UNION ALL
    SELECT i.resolved_at,'resolved',i.id,i.name,'Monitoring',
           concat_ws(' · ',i.host,i.service),'resolved',false FROM operational_incidents i
       WHERE i.state='resolved'
    UNION ALL
    SELECT h.created_at,'policy',h.id,h.action,
         CASE WHEN h.actor='human:'||$1 THEN 'You'
              WHEN h.actor LIKE 'human:%' THEN 'Operator' ELSE 'Automation' END,
         coalesce(s.action,h.target),'changed',h.actor NOT LIKE 'human:%'
      FROM operation_audit h LEFT JOIN job_schedules s ON h.action LIKE 'jobs.schedule%' AND h.target=s.id::text
      WHERE h.action IN ('jobs.schedule_enabled','jobs.schedule_disabled','jobs.schedule_changed',
          'updates.digest_enabled','updates.digest_disabled','updates.automatic_enabled','updates.automatic_disabled',
          'worker.paused','worker.resumed','releases.policy_changed','releases.policy_paused','releases.policy_resumed')
)
SELECT to_jsonb(item) FROM (
    SELECT at,kind,id,title,actor,reason,outcome,automatic FROM changes
    WHERE at>=$2 AND (at,id,kind)<($3,$4,$5)
      AND CASE $6::text
        WHEN 'agents' THEN kind='agent'
        WHEN 'jobs' THEN kind='job'
        WHEN 'automated' THEN automatic
        WHEN 'incidents' THEN kind IN ('opened','resolved')
        WHEN 'settings' THEN kind='policy'
        WHEN 'issues' THEN outcome IN ('failed','timed_out','incomplete','needs_attention','interrupted','opened')
        ELSE true END
      AND ($7::text='' OR strpos(lower(concat_ws(' ',title,actor,reason,outcome)),lower($7))>0)
    ORDER BY at DESC,id DESC,kind DESC LIMIT $8
) item
