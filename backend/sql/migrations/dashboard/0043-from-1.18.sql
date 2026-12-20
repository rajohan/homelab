-- Upgrade the released 1.18 schema directly to the 2.0 baseline.
-- New installations use baseline/dashboard.sql and never execute this file.

-- Operator commands may share the browser with Mira. Direct navigation
-- and input still require a handover. Keep the idle and payload checks.
ALTER TABLE public.mira_browser_consoles
    DROP CONSTRAINT mira_browser_console_state,
    ADD CONSTRAINT mira_browser_console_state CHECK (
        (state = 'idle' AND payload IS NULL AND method IS NULL AND expires_at IS NULL)
        OR (
            state IN ('queued', 'claimed')
            AND command_id IS NOT NULL
            AND method IS NOT NULL
            AND (
                method IN ('observe', 'tabs', 'upload', 'download')
                OR (controller = 'human' AND method IN ('navigate', 'act'))
            )
            AND expires_at IS NOT NULL
            AND ((state = 'queued' AND payload IS NOT NULL)
                OR (state = 'claimed' AND payload IS NULL))
        )
    );

-- Conversation settings select the requested model. Run settings and usage
-- record the actual selection. The old provider-thread cache is never read.
ALTER TABLE public.mira_conversations DROP COLUMN model;

-- Task recovery now follows the original request and tool receipts.
-- Remove only the retired review markers, leaving task and run history intact.
DROP TABLE public.mira_task_run_reviews;
ALTER TABLE public.mira_runs
    DROP COLUMN reviewed_run_id,
    DROP COLUMN followup_resolution;

-- Retire the instructions for the removed review workflow. Match the
-- original writer's state and exact wording. Keep the outcome and evidence.
UPDATE public.mira_runs AS r
SET message = wording.current_text
FROM (VALUES
    ('The executor disconnected. Review this run before continuing; actions were not replayed.',
     'Mira disconnected before the run finished.'),
    ('An action outcome needs review before continuing.',
     'One or more actions have an unknown outcome.'),
    ('The reply could not be verified. Review this run before continuing; actions were not replayed.',
     'Mira could not confirm the final reply.')
) AS wording(old_text, current_text)
WHERE r.state = 'needs_attention' AND r.message = wording.old_text;

UPDATE public.mira_tool_receipts
SET message = 'Mira could not confirm the outcome of this action.'
WHERE state = 'unknown' AND NOT read_only
  AND message = 'The tool receipt was not completed. Review before continuing.';

-- A note on one unfinished step belongs only to that run and that step.
-- Ordinary follow-ups and assignments keep their existing delivery rules.
ALTER TABLE public.mira_chat_inputs
    ADD COLUMN step_number smallint,
    ADD COLUMN step_label text,
    ADD CONSTRAINT mira_chat_inputs_step CHECK (
        (step_number IS NULL AND step_label IS NULL)
        OR (NOT handoff AND step_number IS NOT NULL AND step_number BETWEEN 1 AND 32
            AND step_label IS NOT NULL AND length(step_label) BETWEEN 1 AND 240)
    );

-- Flows are named, versioned operator choices. Runs keep a bounded record of
-- the steps they actually used, even if the original definition is later edited.
CREATE TABLE public.mira_flows (
    id uuid PRIMARY KEY,
    owner text NOT NULL,
    name text NOT NULL CHECK (length(name) BETWEEN 1 AND 64),
    steps jsonb NOT NULL CHECK (jsonb_typeof(steps) = 'array' AND jsonb_array_length(steps) BETWEEN 2 AND 24),
    version integer NOT NULL DEFAULT 1
);
CREATE UNIQUE INDEX mira_flows_name ON public.mira_flows (owner, lower(name));

ALTER TABLE public.mira_agents
    ADD COLUMN flow_id uuid REFERENCES public.mira_flows(id);

-- The first assignment identifies the flow. Other work steps are siblings
-- under the same lease and can never widen the original delegation.
CREATE TABLE public.mira_flow_runs (
    id uuid PRIMARY KEY REFERENCES public.mira_conversations(id) ON DELETE CASCADE,
    owner text NOT NULL,
    parent_run_id uuid NOT NULL REFERENCES public.mira_runs(id) ON DELETE CASCADE,
    flow_id uuid NOT NULL,
    version integer NOT NULL,
    direct boolean NOT NULL,
    state text NOT NULL CHECK (state IN ('working','reviewing','completed','blocked','interrupted')),
    details jsonb NOT NULL,
    requires_review boolean NOT NULL DEFAULT false,
    edits_sha256 text CHECK (edits_sha256 ~ '^[a-f0-9]{64}$'),
    updated_at timestamp with time zone NOT NULL DEFAULT now()
);
CREATE INDEX mira_flow_runs_parent ON public.mira_flow_runs (parent_run_id);
ALTER TABLE public.mira_conversations ADD COLUMN flow_run_id uuid;

-- Operator-added pull request links. Publications already link their own
-- checks and chats. They need no second record here.
CREATE TABLE public.mira_git_links (
    id uuid PRIMARY KEY,
    owner text NOT NULL,
    conversation_id uuid REFERENCES public.mira_conversations(id) ON DELETE CASCADE,
    task_id uuid REFERENCES public.mira_tasks(id) ON DELETE CASCADE,
    number integer NOT NULL CHECK (number > 0),
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK (num_nonnulls(conversation_id, task_id) = 1),
    UNIQUE NULLS NOT DISTINCT (owner, conversation_id, task_id, number)
);

-- An on-demand, read-only handoff. Only the executor can contact GitHub.
-- Pages and repository checks share the same expiry and consent version.
-- A repository check has no PR number or page and stores only its outcome.
CREATE UNLOGGED TABLE public.mira_git_reads (
    id uuid PRIMARY KEY,
    owner text NOT NULL,
    binding_hash text NOT NULL,
    control_version integer NOT NULL,
    number integer CHECK (number > 0),
    page integer CHECK (page BETWEEN 1 AND 100),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    started_at timestamptz,
    finished_at timestamptz,
    result jsonb,
    CONSTRAINT mira_git_reads_target CHECK (
        (number IS NULL) = (page IS NULL)
        AND (number IS NOT NULL OR result IS NULL OR result = 'true'::jsonb)
    ),
    CHECK (result IS NULL OR octet_length(result::text) <= 1048576),
    UNIQUE NULLS NOT DISTINCT (owner, number, page)
);

-- A revision is also the audit id for the current text. The original id
-- stays stable for paging. Scheduler notes and work outcomes have no revision.
ALTER TABLE public.mira_progress
    ADD COLUMN revision uuid,
    ADD COLUMN edited_at timestamptz,
    ADD CONSTRAINT mira_progress_edited_comment CHECK
        (edited_at IS NULL OR (revision IS NOT NULL AND revision <> id));

-- An operator can also start work from the task. That action writes a
-- similarly attributed receipt, but only comments share the original audit id.
UPDATE public.mira_progress p SET revision=p.id
FROM public.mira_tasks t, public.mira_audit a
WHERE t.id=p.task_id AND t.owner=a.owner AND t.deleted_at IS NULL
    AND p.actor='human:'||t.owner AND a.actor=p.actor AND a.target=t.id::text
    AND a.action='task.progress_added' AND a.id=p.id;

CREATE UNIQUE INDEX mira_progress_revision ON public.mira_progress (revision)
    WHERE revision IS NOT NULL;

-- Keep the existing read paths indexed as corrections join the stream of
-- operator feedback. No comment contents go into the audit or event stream.
DROP INDEX public.mira_audit_task_changes_latest;
DROP INDEX public.mira_audit_task_changes_recent;
DROP INDEX public.mira_audit_task_work_latest;
DROP INDEX public.mira_audit_task_work_recent;
CREATE INDEX mira_audit_task_changes_latest ON public.mira_audit (owner,target,created_at DESC NULLS LAST,id DESC NULLS LAST)
    WHERE actor='human:'||owner AND action IN ('task.created','task.updated','task.progress_added','task.progress_edited','task.progress_deleted');
CREATE INDEX mira_audit_task_changes_recent ON public.mira_audit (created_at)
    WHERE actor='human:'||owner AND action IN ('task.created','task.updated','task.progress_added','task.progress_edited','task.progress_deleted');
CREATE INDEX mira_audit_task_work_latest ON public.mira_audit (owner,target,id DESC NULLS LAST)
    WHERE actor='human:'||owner AND action IN ('task.created','task.updated','task.progress_added','task.progress_edited','task.progress_deleted');
CREATE INDEX mira_audit_task_work_recent ON public.mira_audit (created_at)
    WHERE actor='human:'||owner AND action IN ('task.auto_start_requested','task.resume_requested','task.updated','task.progress_added','task.progress_edited','task.progress_deleted');

-- Keep short public milestones in the conversation's existing journal. A
-- streamed summary may continue across a milestone, but never append to one.
ALTER TABLE public.mira_work_notes
    ADD COLUMN event text CHECK (length(event) BETWEEN 1 AND 40);

CREATE OR REPLACE FUNCTION public.record_mira_work_note() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE previous_id uuid; note text; addition text; previous_size integer; consumed integer; portion integer;
BEGIN
    note=NEW.activity->>'thinking';
    IF note IS NULL OR note='' THEN RETURN NEW; END IF;
    IF note IS NOT DISTINCT FROM OLD.activity->>'thinking'
        AND NEW.activity->>'thinkingId' IS NOT DISTINCT FROM OLD.activity->>'thinkingId'
        AND NEW.activity->>'thinkingOffset' IS NOT DISTINCT FROM OLD.activity->>'thinkingOffset' THEN RETURN NEW; END IF;
    addition=note;
    IF NEW.activity->>'thinkingId' IS NOT NULL AND NEW.activity->>'thinkingId'=OLD.activity->>'thinkingId' THEN
        consumed=coalesce((OLD.activity->>'thinkingOffset')::integer,0)+length(coalesce(OLD.activity->>'thinking',''))-coalesce((NEW.activity->>'thinkingOffset')::integer,0);
        addition=substring(note FROM greatest(0,consumed)+1);
        IF consumed<0 THEN addition=E'[Earlier note text was not observed]\n' || addition; END IF;
        SELECT id,length(content) INTO previous_id,previous_size FROM mira_work_notes WHERE run_id=NEW.id AND event IS NULL ORDER BY created_at DESC,id DESC LIMIT 1;
    ELSIF NEW.activity->>'thinkingId' IS NULL AND OLD.activity->>'thinkingId' IS NULL
        AND coalesce(OLD.activity->>'thinking','')<>'' AND starts_with(note,OLD.activity->>'thinking') THEN
        addition=substring(note FROM length(OLD.activity->>'thinking')+1);
        SELECT id,length(content) INTO previous_id,previous_size FROM mira_work_notes WHERE run_id=NEW.id AND event IS NULL ORDER BY created_at DESC,id DESC LIMIT 1;
    ELSIF coalesce((NEW.activity->>'thinkingOffset')::integer,0)>0 THEN
        addition=E'[Earlier note text was not observed]\n' || addition;
    END IF;
    WHILE length(addition)>0 LOOP
        IF previous_id IS NOT NULL AND previous_size<8000 THEN
            portion=least(8000-previous_size,length(addition));
            UPDATE mira_work_notes SET content=content || left(addition,portion) WHERE id=previous_id;
        ELSE
            portion=least(8000,length(addition));
            INSERT INTO mira_work_notes(id,run_id,content,created_at) VALUES(gen_random_uuid(),NEW.id,left(addition,portion),clock_timestamp());
        END IF;
        addition=substring(addition FROM portion+1);
        previous_id=NULL;
    END LOOP;
    RETURN NEW;
END;
$$;

-- Store agent handoffs separately from the operator's own text. A follow-up
-- records only the public review excerpt the operator explicitly selected.
ALTER TABLE public.mira_messages
    ADD COLUMN work_context jsonb
    CHECK (work_context IS NULL OR
           (role = 'user' AND jsonb_typeof(work_context) = 'object'));

-- Retire local social and website publishing together. Reports, conversations,
-- tool receipts and external accounts are independent of these queues.
LOCK TABLE public.mira_social_drafts, public.mira_publications IN ACCESS EXCLUSIVE MODE;
DO $$
BEGIN
    IF EXISTS (SELECT FROM public.mira_social_drafts WHERE state IN ('publishing', 'verifying')) THEN
        RAISE EXCEPTION 'Finish or reconcile active Moltbook requests before upgrading.';
    END IF;
    IF EXISTS (SELECT FROM public.mira_publications WHERE state IN ('queued', 'publishing')) THEN
        RAISE EXCEPTION 'Cancel or finish pending website publications before upgrading.';
    END IF;
END;
$$;

DELETE FROM public.homelab_event_webhooks WHERE stream IN ('social', 'publication');
DELETE FROM public.homelab_domain_events WHERE stream IN ('social', 'publication');
DELETE FROM public.homelab_event_heads WHERE stream IN ('social', 'publication');

-- Remove both grants in one update, even for an account that held both.
WITH retired AS (
    SELECT ARRAY['mira:social:read', 'mira:publications:read'] AS grants
), changed AS (
    UPDATE public.automation_accounts
    SET capabilities = capabilities - retired.grants,
        version = version + 1,
        disabled_at = CASE WHEN capabilities - retired.grants = '[]'::jsonb
            THEN coalesce(disabled_at, now()) ELSE disabled_at END
    FROM retired
    WHERE capabilities ?| retired.grants
    RETURNING id, capabilities
)
UPDATE public.automation_credentials AS c
SET revoked_at = now()
FROM changed
WHERE c.account_id = changed.id AND c.revoked_at IS NULL AND changed.capabilities = '[]'::jsonb;

DELETE FROM public.mira_integration_receivers WHERE key IN ('moltbook', 'moltbook-publish', 'here-now');
DELETE FROM public.mira_control_windows
    WHERE key IN ('integration:moltbook', 'integration:moltbook-publish', 'skill:moltbook',
                  'integration:here-now', 'skill:here-now');
DELETE FROM public.mira_switches
    WHERE key IN ('integration:moltbook', 'integration:moltbook-publish', 'skill:moltbook',
                  'integration:here-now', 'skill:here-now');
DROP TABLE public.mira_social_drafts, public.mira_social_cooldowns, public.mira_publications;

-- Seek distinct job descriptions and retain only successful runs with warnings here.
CREATE INDEX job_runs_search ON public.job_runs USING btree (label, action, requested_by);

CREATE INDEX job_runs_warnings ON public.job_runs USING btree (created_at, id) WHERE state = 'succeeded' AND results @? '$[*].warnings[*]';

-- Only a timed custom run can inherit its operator-selected scope.
ALTER TABLE public.mira_automations ADD COLUMN maintenance jsonb;
ALTER TABLE public.mira_runs ADD COLUMN maintenance_version integer;

-- A scoped maintenance window is a timed appointment. Ordinary appointments keep NULL.
ALTER TABLE public.mira_calendar_events ADD COLUMN maintenance jsonb,
    ADD COLUMN maintenance_source text,
    DROP CONSTRAINT mira_calendar_creator,
    ADD CONSTRAINT mira_calendar_creator CHECK ((created_by = ANY (ARRAY['operator'::text, 'mira'::text, 'system'::text])));
CREATE INDEX mira_calendar_source ON public.mira_calendar_events USING btree (maintenance_source) WHERE (maintenance_source IS NOT NULL);
CREATE INDEX mira_calendar_maintenance ON public.mira_calendar_events USING btree (owner, starts_at, id) WHERE (maintenance IS NOT NULL);

-- Requests bind the owner to the signed-in user. One bounded revision per section.
CREATE TABLE public.dashboard_saved_views (
    owner text NOT NULL,
    section text NOT NULL,
    revision uuid NOT NULL,
    views jsonb NOT NULL,
    CONSTRAINT dashboard_saved_views_pkey PRIMARY KEY (owner, section),
    CONSTRAINT dashboard_saved_views_limit CHECK (jsonb_typeof(views) = 'array' AND jsonb_array_length(views) <= 16 AND octet_length(views::text) <= 32768)
);
