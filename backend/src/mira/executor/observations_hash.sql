-- Only compare operator-visible state. Scheduled checks run as often as once a
-- minute. Their IDs, progress and collection timestamps are not state transitions.
WITH schedules AS (
    SELECT s.action, s.version, s.enabled, last.state, last.warnings
    FROM job_schedules s
    LEFT JOIN LATERAL (
        SELECT state, jsonb_path_query_array(results, '$[*].warnings[*]') AS warnings
        FROM job_runs
        -- A closed range keeps both columns of job_runs_action_history in
        -- the sort even when a single job dominates the statistics.
        WHERE action BETWEEN s.action AND s.action AND state NOT IN ('queued', 'running')
        ORDER BY action DESC, id DESC LIMIT 1
    ) last ON true
), samples AS (
    SELECT key,
        CASE
            WHEN key IN ('infrastructure', 'infrastructure.inventory', 'alerts', 'monitoring.rules', 'backups')
                OR starts_with(key, 'updates.restart:') THEN captured_at < now() - interval '3 minutes'
            WHEN key = 'applications.inventory' OR starts_with(key, 'maintenance:')
                THEN captured_at <= now() - interval '2 minutes' OR captured_at > now()
            WHEN key = 'backups.catalog' THEN captured_at < now() - interval '15 minutes'
            WHEN key = 'homelab.release' THEN captured_at <= now() - interval '20 minutes'
            WHEN key = 'homelab.dependencies' OR starts_with(key, 'configuration:')
                THEN captured_at <= now() - interval '2 hours'
            WHEN starts_with(key, 'updates:') OR starts_with(key, 'updates.resolved:')
                THEN captured_at < now() - interval '26 hours' OR
                    CASE
                        WHEN (value->'coveredKinds' ? 'os') IS NOT TRUE THEN false
                        WHEN pg_input_is_valid(value->>'repositoryMetadataAt', 'timestamptz')
                            THEN (value->>'repositoryMetadataAt')::timestamptz < now() - interval '48 hours'
                        ELSE true
                    END
        END AS stale,
        CASE
            WHEN jsonb_typeof(value) <> 'object' THEN value
            WHEN key = 'infrastructure.inventory' THEN (
                SELECT jsonb_agg(jsonb_build_array(section, item->'id', item->'name', item->'state',
                    item->'restarts', item->'startedAt', item->'guestMetricsAvailable', item->'readOnly',
                    item->'onBattery', item->'lowBattery', item->'forcedShutdown')
                    ORDER BY section, item->>'id')
                FROM unnest(ARRAY['hosts','services','applications','storage','filesystems','diskHealth','power']) section
                CROSS JOIN LATERAL jsonb_array_elements(
                    CASE WHEN jsonb_typeof(value->section) = 'array' THEN value->section END) item
            )
            WHEN key = 'monitoring.rules' THEN (
                SELECT jsonb_agg(CASE WHEN jsonb_typeof(rule)='object' THEN rule - 'lastEvaluationAt' ELSE rule END ORDER BY rule->>'id')
                FROM jsonb_array_elements(CASE WHEN jsonb_typeof(value->'rules') = 'array' THEN value->'rules' END) rule
            )
            WHEN starts_with(key, 'maintenance:') THEN value #- '{lastMeasured,capturedAt}'
            WHEN starts_with(key, 'configuration:') THEN value - 'reportedAt'
            WHEN starts_with(key, 'updates.restart:') THEN value - 'observedAt'
            WHEN starts_with(key, 'updates:') OR starts_with(key, 'updates.resolved:') THEN
                value - ARRAY['capturedAt','repositoryMetadataAt','aptObservedAt','rebootObservedAt']
            WHEN key = 'applications.inventory' THEN (
                SELECT jsonb_agg(jsonb_build_array(host->'id', host->'label', host->'available',
                    (SELECT jsonb_agg(app ORDER BY app->>'id') FROM jsonb_array_elements(
                        CASE WHEN jsonb_typeof(host->'applications')='array' THEN host->'applications' END) app)
                ) ORDER BY host->>'id')
                FROM jsonb_array_elements(CASE WHEN jsonb_typeof(value->'hosts')='array' THEN value->'hosts' END) host
            )
            WHEN key IN ('infrastructure','backups','backups.catalog')
                THEN value - 'capturedAt'
            WHEN key IN ('alerts','homelab.release','homelab.dependencies') THEN value
            ELSE to_jsonb(captured_at)
        END AS observation
    FROM operation_snapshots
)
SELECT encode(sha256(convert_to(jsonb_build_object(
    'tasks', COALESCE((SELECT jsonb_agg(to_jsonb(data)) FROM (SELECT count(*)::text AS count,coalesce(bit_xor(hashtextextended(concat_ws(':',id,version,status<>'done' AND due_at<=now()),0)),0)::text AS digest,coalesce(bit_xor(hashtextextended(concat_ws(':',id,version,status<>'done' AND due_at<=now()),1)),0)::text AS verification FROM mira_tasks WHERE owner=$1 AND deleted_at IS NULL) data), '[]'::jsonb),
    'progress', COALESCE((SELECT jsonb_agg(to_jsonb(data)) FROM (SELECT count(*)::text AS count,coalesce(bit_xor(hashtextextended(concat_ws(':',p.task_id,p.id,p.revision),0)),0)::text AS digest,coalesce(bit_xor(hashtextextended(concat_ws(':',p.task_id,p.id,p.revision),1)),0)::text AS verification FROM mira_progress p JOIN mira_tasks t ON t.id=p.task_id WHERE t.owner=$1 AND t.deleted_at IS NULL) data), '[]'::jsonb),
    'memory', COALESCE((SELECT jsonb_agg(to_jsonb(data)) FROM (SELECT count(*)::text AS count,coalesce(bit_xor(hashtextextended(concat_ws(':',id,version),0)),0)::text AS digest,coalesce(bit_xor(hashtextextended(concat_ws(':',id,version),1)),0)::text AS verification FROM mira_memory WHERE owner=$1) data), '[]'::jsonb),
    'controls', COALESCE((SELECT jsonb_agg(to_jsonb(data)) FROM (SELECT s.key,s.enabled,s.reason,COALESCE(s.skill_resume_at,s.until) AS until,a.title AS automation FROM mira_switches s LEFT JOIN mira_automations a ON s.key='automation:'||a.id::text AND a.owner=s.owner WHERE s.owner=$1 AND (s.key NOT LIKE 'automation:%' OR (a.id IS NOT NULL AND a.deleted_at IS NULL)) ORDER BY s.key) data), '[]'::jsonb),
    'reports', COALESCE((SELECT jsonb_agg(to_jsonb(data)) FROM (SELECT p.id,p.version,p.archived_at FROM mira_reports p LEFT JOIN mira_runs r ON r.id=p.run_id AND r.owner=p.owner WHERE p.owner=$1 AND p.deleted_at IS NULL AND p.run_id IS DISTINCT FROM $2::uuid AND (r.automation_id IS NULL OR r.automation_id IS DISTINCT FROM (SELECT automation_id FROM mira_runs WHERE id=$2 AND owner=$1)) ORDER BY p.id DESC LIMIT 30) data), '[]'::jsonb),
    'incidents', COALESCE((SELECT jsonb_agg(to_jsonb(data)) FROM (SELECT id, name, host, service, severity FROM operational_incidents WHERE state = 'active' ORDER BY id) data), '[]'::jsonb),
    'paused', (SELECT paused FROM worker_control WHERE id=1),
    'schedules', (SELECT jsonb_agg(s ORDER BY action) FROM schedules s),
    -- Keep in-flight work and terminal job notices separate. Polling cannot evict
    -- an operator's result from the window between two heartbeat runs.
    'jobs', (SELECT jsonb_agg(j ORDER BY id) FROM (
        SELECT id,state FROM job_runs WHERE state IN ('queued','running')
        AND requested_by <> 'system:scheduler' ORDER BY id DESC LIMIT 30
    ) j),
    'results', (SELECT jsonb_agg(source_key ORDER BY source_key) FROM (
        SELECT source_key FROM dashboard_notifications WHERE source='jobs' AND recipient IS NULL
        ORDER BY source_key DESC LIMIT 30
    ) j),
    'snapshots', (SELECT jsonb_agg(jsonb_build_array(key, stale, sha256(convert_to(observation::text, 'UTF8')))
        ORDER BY key) FROM samples),
    'runs', COALESCE((SELECT jsonb_agg(to_jsonb(data)) FROM (SELECT id,state FROM mira_runs WHERE owner=$1 AND id<>$2::uuid AND (automation_id IS NULL OR automation_id IS DISTINCT FROM (SELECT automation_id FROM mira_runs WHERE id=$2 AND owner=$1) OR state IN ('failed','needs_attention','interrupted')) ORDER BY id DESC LIMIT 30) data), '[]'::jsonb),
    'events', COALESCE((SELECT jsonb_agg(to_jsonb(data)) FROM (SELECT e.id FROM mira_event_deliveries d JOIN mira_events e ON e.id=d.event_id JOIN mira_runs r ON r.id=d.run_id WHERE r.id=$2 AND r.owner=$1 AND e.owner=$1 AND d.automation_id=r.automation_id ORDER BY e.id) data), '[]'::jsonb)
)::text, 'UTF8')), 'hex')
