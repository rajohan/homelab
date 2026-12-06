-- All application writers are drained by the release host before schema changes.
-- Refuse an old writer or a live external resource instead of abandoning its lease.
SET LOCAL lock_timeout = '15s';
LOCK TABLE mira_daytona_jobs, mira_code_publications, mira_improvements IN ACCESS EXCLUSIVE MODE;
LOCK TABLE mira_attachments, mira_messages, mira_publications, mira_mail_drafts IN SHARE ROW EXCLUSIVE MODE;

DO $$
BEGIN
    IF EXISTS (
        SELECT FROM mira_daytona_jobs WHERE execution_target = 'daytona'
        AND (state = 'running' OR cleanup = 'pending' OR lease_expires_at > clock_timestamp()
            OR (sandbox_id IS NOT NULL AND cleanup NOT IN ('confirmed', 'operator_confirmed')))
    ) THEN
        RAISE EXCEPTION 'Finish Daytona sandbox cleanup with the installed release before upgrading.';
    END IF;
    IF EXISTS (
        SELECT FROM mira_code_publications p JOIN mira_daytona_jobs j ON p.check_id = j.id
        WHERE j.execution_target = 'daytona' AND
            (j.owner <> p.owner OR p.state IN ('publishing', 'needs_attention') OR p.inspection_token IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'Reconcile the outstanding code publication before retiring its cloud check.';
    END IF;
END
$$;

-- The regular attachment purger owns physical files. Keep files shared with
-- conversations, local jobs or any publication, including their historical inputs.
UPDATE mira_attachments a SET deleted_at = now(), name = 'Deleted file'
WHERE a.deleted_at IS NULL AND a.work_run_id IS NULL
    AND EXISTS (
        SELECT FROM mira_daytona_jobs j WHERE j.execution_target = 'daytona' AND j.owner = a.owner
          AND (j.id = a.work_job_id OR j.files @> jsonb_build_array(jsonb_build_object('id', a.id::text)))
    )
    AND NOT EXISTS (
        SELECT FROM mira_messages m JOIN mira_conversations c ON c.id = m.conversation_id
        WHERE c.owner = a.owner AND m.attachment_ids @> jsonb_build_array(a.id::text)
    )
    AND NOT EXISTS (
        SELECT FROM mira_daytona_jobs j WHERE j.execution_target = 'main' AND j.owner = a.owner
          AND (j.id = a.work_job_id OR j.files @> jsonb_build_array(jsonb_build_object('id', a.id::text))
               OR j.content->'inputs' @> jsonb_build_array(jsonb_build_object('id', a.id::text)))
    )
    AND NOT EXISTS (SELECT FROM mira_code_publications p WHERE p.owner = a.owner AND p.content->'edits'->>'id' = a.id::text)
    AND NOT EXISTS (SELECT FROM mira_improvements i WHERE i.owner = a.owner AND i.id = a.id)
    AND NOT EXISTS (SELECT FROM mira_publications p WHERE p.owner = a.owner AND p.content->'files' @> jsonb_build_array(jsonb_build_object('id', a.id::text)))
    AND NOT EXISTS (SELECT FROM mira_mail_drafts d WHERE d.owner = a.owner AND d.content->'attachments' @> jsonb_build_array(jsonb_build_object('id', a.id::text)));

UPDATE mira_attachments a SET work_job_id = NULL
FROM mira_daytona_jobs j WHERE j.execution_target = 'daytona' AND j.owner = a.owner AND a.work_job_id = j.id;

-- A publication may already have created a real PR. Keep its history and audit,
-- and cancel unsent work rather than silently replaying it on another executor.
ALTER TABLE mira_code_publications ALTER COLUMN check_id DROP NOT NULL;
UPDATE mira_code_publications p SET check_id = NULL,
    state = CASE WHEN p.state IN ('draft', 'queued') THEN 'cancelled' ELSE p.state END,
    message = CASE WHEN p.state IN ('draft', 'queued') THEN 'The cloud check for this publication was retired.' ELSE p.message END,
    version = p.version + 1, updated_at = now()
FROM mira_daytona_jobs j WHERE j.execution_target = 'daytona' AND j.owner = p.owner AND p.check_id = j.id;
ALTER TABLE mira_code_publications ADD CONSTRAINT mira_code_check_reference
    CHECK (check_id IS NOT NULL OR state IN ('published', 'cancelled'));
UPDATE mira_improvements i SET state = 'cancelled', message = 'The cloud code check was retired.',
    lease_token = NULL, lease_expires_at = NULL, updated_at = now()
FROM mira_daytona_jobs j WHERE j.execution_target = 'daytona' AND j.owner = i.owner AND j.id = i.id
    AND i.state IN ('queued','checking','publishing','needs_attention');
DELETE FROM mira_daytona_jobs WHERE execution_target = 'daytona';

DELETE FROM mira_switches WHERE key = 'integration:daytona';
DELETE FROM mira_integration_receivers WHERE key = 'daytona';
DELETE FROM mira_integration_state WHERE key = 'daytona';

-- Old local jobs shared this stream. Preserve event and subscriber cursor positions.
UPDATE homelab_event_heads SET stream = 'code_jobs' WHERE stream = 'daytona';
UPDATE homelab_event_webhooks SET stream = 'code_jobs' WHERE stream = 'daytona';
UPDATE homelab_domain_events SET stream = 'code_jobs', kind = regexp_replace(kind, '^daytona\.', 'code_jobs.') WHERE stream = 'daytona';

ALTER TABLE mira_chat_inputs DROP COLUMN daytona_requested;
ALTER TABLE mira_runs DROP COLUMN daytona_requested;
ALTER TABLE mira_improvements RENAME COLUMN daytona_control TO code_control;
ALTER TABLE mira_improvements RENAME COLUMN cloud_hash TO check_hash;

-- Only adopt the Memory upkeep prompt shipped in 1.0.1. An operator may have
-- changed the time, delivery or switch independently of the instructions.
WITH adopted AS (
    UPDATE mira_automations SET kind = 'memory', version = version + 1
    WHERE deleted_at IS NULL AND kind = 'custom' AND title = 'Memory upkeep'
      AND sha256(convert_to(prompt, 'UTF8')) = decode('42bdcc579935af11dbb9677dbf38b6a565d1fe54747f49ea36b6de5806d4cfc8', 'hex')
    RETURNING id, owner, prompt
), queued AS (
    SELECT r.id, (r.started_at IS NULL AND r.lease_token IS NULL AND NOT r.cancel_requested
        AND r.task_id IS NULL AND r.workspace_request IS NULL AND r.source_computer IS NULL
        AND EXISTS (
            SELECT FROM mira_conversations c
            JOIN mira_messages m ON m.conversation_id = c.id AND m.id = r.user_message_id
            JOIN mira_messages reply ON reply.conversation_id = c.id AND reply.id = r.assistant_message_id
            WHERE c.id = r.conversation_id AND c.owner = r.owner AND c.archived_at IS NULL
              AND c.deleted_at IS NULL AND c.provider_thread IS NULL
              AND m.role = 'user' AND m.state = 'completed' AND m.content = a.prompt AND m.attachment_ids = '[]' AND m.parts = '[]'
              AND reply.role = 'assistant' AND reply.state = 'queued' AND reply.content = '' AND reply.parts = '[]' AND reply.attachment_ids = '[]'
              AND NOT EXISTS (SELECT FROM mira_messages other WHERE other.conversation_id = c.id
                              AND other.id NOT IN (m.id, reply.id))
        )) AS original
    FROM adopted a JOIN mira_runs r ON r.automation_id = a.id AND r.owner = a.owner
    WHERE r.state = 'queued' AND r.automation_kind = 'custom'
), classified AS (
    UPDATE mira_runs r SET automation_kind = CASE WHEN q.original THEN 'memory' ELSE r.automation_kind END,
        state = CASE WHEN q.original THEN 'queued' ELSE 'interrupted' END,
        finished_at = CASE WHEN q.original THEN r.finished_at ELSE now() END,
        message = CASE WHEN q.original THEN r.message ELSE 'Memory upkeep changed before this run started. Review the input before starting a new run.' END
    FROM queued q WHERE r.id = q.id
    RETURNING r.assistant_message_id, r.state
)
UPDATE mira_messages m SET state = 'interrupted' FROM classified r
WHERE r.state = 'interrupted' AND m.id = r.assistant_message_id AND m.state = 'queued';

UPDATE mira_automations SET settings = settings - 'executionTarget' WHERE settings ? 'executionTarget';
UPDATE mira_conversations SET settings = settings - 'executionTarget' WHERE settings ? 'executionTarget';
UPDATE mira_runs SET settings = settings - 'executionTarget' WHERE settings ? 'executionTarget';
ALTER TABLE mira_automations ALTER COLUMN settings SET DEFAULT '{"model":null,"effort":null,"serviceTier":null}';
ALTER TABLE mira_conversations ALTER COLUMN settings SET DEFAULT '{"model":null,"effort":null,"serviceTier":null}';
ALTER TABLE mira_runs ALTER COLUMN settings SET DEFAULT '{"model":null,"effort":null,"serviceTier":null}';

ALTER TABLE mira_daytona_jobs RENAME TO mira_code_jobs;
DROP INDEX mira_daytona_admission;
ALTER TABLE mira_code_jobs
    DROP CONSTRAINT mira_code_local_receipt,
    DROP CONSTRAINT mira_daytona_cleanup,
    DROP COLUMN sandbox_id,
    DROP COLUMN command_id,
    DROP COLUMN upload_index,
    DROP COLUMN delete_attempted,
    DROP COLUMN cleanup_resolution,
    DROP COLUMN execution_target,
    ADD CONSTRAINT mira_code_local_receipt CHECK (local_container_id IS NULL OR local_container_id ~ '^[a-f0-9]{64}$'),
    ADD CONSTRAINT mira_code_jobs_cleanup CHECK (cleanup IN ('not_needed','pending','confirmed'));
-- PostgreSQL 18 also names NOT NULL constraints. Renaming a table/column
-- keeps the old names; align these with a newly initialized database.
DO $$
DECLARE name text;
BEGIN
    FOR name IN SELECT conname FROM pg_constraint WHERE conrelid = 'mira_code_jobs'::regclass AND starts_with(conname, 'mira_daytona_')
    LOOP
        EXECUTE format('ALTER TABLE mira_code_jobs RENAME CONSTRAINT %I TO %I',
            name, regexp_replace(name, '^mira_daytona_(jobs_)?', 'mira_code_jobs_'));
    END LOOP;
END
$$;
ALTER TABLE mira_improvements RENAME CONSTRAINT mira_improvements_daytona_control_not_null TO mira_improvements_code_control_not_null;
ALTER INDEX mira_daytona_dispatch RENAME TO mira_code_jobs_dispatch;
ALTER INDEX mira_daytona_owner RENAME TO mira_code_jobs_owner;
ALTER INDEX mira_daytona_single_active RENAME TO mira_code_jobs_single_active;
ALTER TABLE mira_code_publications RENAME CONSTRAINT mira_code_publications_check_id_mira_daytona_jobs_id_fkey TO mira_code_publications_check_id_mira_code_jobs_id_fkey;
