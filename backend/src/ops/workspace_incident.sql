-- The public incident ID is stable for the same Alertmanager fingerprint
-- and start. Host or service names alone are not evidence of causality.
WITH selected AS (
 SELECT id,name,host,service,started_at,resolved_at FROM operational_incidents WHERE id=$2
), past AS (
 SELECT i.id, i.started_at AS at, i.state AS outcome
 FROM operational_incidents i JOIN selected s ON i.name=s.name
   AND i.host IS NOT DISTINCT FROM s.host AND i.service IS NOT DISTINCT FROM s.service
 WHERE (i.started_at,i.id)<(s.started_at,s.id)
 ORDER BY i.started_at DESC,i.id DESC LIMIT 5
), work AS (
 SELECT t.task_number AS number,t.title,t.status AS outcome,t.created_at AS at
 FROM selected s JOIN mira_tasks t ON t.owner=$1 AND t.deleted_at IS NULL
 WHERE t.created_at>=s.started_at AND strpos(t.description,s.id::text)>0
 ORDER BY t.created_at DESC,t.id DESC LIMIT 6
), latest AS MATERIALIZED (
 SELECT r.id,r.state AS outcome,r.created_at AS at,c.title,r.user_message_id
 FROM selected s JOIN mira_runs r ON r.owner=$1 AND r.created_at>=s.started_at
 JOIN mira_conversations c ON c.owner=r.owner AND c.id=r.conversation_id
 WHERE c.archived_at IS NULL AND c.deleted_at IS NULL
 ORDER BY r.created_at DESC,r.id DESC LIMIT 400
), agents AS (
 SELECT r.id,r.outcome,r.at,r.title FROM latest r
 JOIN mira_messages m ON m.id=r.user_message_id
 CROSS JOIN selected s
 WHERE strpos(m.content,s.id::text)>0 OR EXISTS(
     SELECT FROM mira_event_deliveries d JOIN mira_events e ON e.id=d.event_id
     WHERE d.run_id=r.id AND e.owner=$1 AND e.kind IN ('incident_opened','incident_resolved')
       AND e.reference=s.id::text)
 ORDER BY r.at DESC,r.id DESC LIMIT 8
), changes AS (
 SELECT j.id,j.label AS title,j.state AS outcome,j.finished_at AS at
 FROM selected s
 JOIN job_runs j ON j.finished_at>=s.started_at-interval '30 minutes'
   AND j.finished_at<=coalesce(s.resolved_at,now())+interval '10 minutes'
 WHERE j.state IN ('succeeded','failed','timed_out','cancelled')
   AND (j.action LIKE 'applications.%' OR j.action LIKE 'maintenance.restart.%' OR j.action LIKE 'maintenance.reported.%'
        OR j.action LIKE 'updates.install.%' OR j.action LIKE 'updates.batch.%' OR j.action='backups.control')
   AND j.action!='applications.discover'
   AND (('updates:'||s.host)=ANY(j.resource_keys) OR (j.action LIKE 'applications.%' AND j.payload->>'host'=s.host))
 ORDER BY j.finished_at DESC,j.id DESC LIMIT 8
)
SELECT jsonb_build_object('earlier',(SELECT coalesce(jsonb_agg(to_jsonb(p) ORDER BY at DESC,id DESC),'[]') FROM past p),
  'tasks',(SELECT coalesce(jsonb_agg(to_jsonb(w) ORDER BY at DESC,number DESC),'[]') FROM work w),
  'agents',(SELECT coalesce(jsonb_agg(to_jsonb(a) ORDER BY at DESC,id DESC),'[]') FROM agents a),
  'jobs',(SELECT coalesce(jsonb_agg(to_jsonb(j) ORDER BY at DESC,id DESC),'[]') FROM changes j))
FROM selected
