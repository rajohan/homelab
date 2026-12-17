CREATE FUNCTION public.count_job_runs() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE changes jsonb;
BEGIN
    IF TG_OP='TRUNCATE' THEN
        PERFORM pg_advisory_xact_lock(1869440354,1);
        UPDATE job_run_counts SET count=0 WHERE count<>0;
        RETURN NULL;
    ELSIF TG_OP='INSERT' THEN
        SELECT jsonb_object_agg(state,n) INTO changes FROM (SELECT state,count(*) AS n FROM added GROUP BY state) c;
    ELSIF TG_OP='DELETE' THEN
        SELECT jsonb_object_agg(state,-n) INTO changes FROM (SELECT state,count(*) AS n FROM removed GROUP BY state) c;
    ELSE
        SELECT jsonb_object_agg(state,n) INTO changes FROM (
            SELECT state,sum(change) AS n FROM (
                SELECT state,1 AS change FROM added UNION ALL SELECT state,-1 FROM removed
            ) c GROUP BY state HAVING sum(change)<>0
        ) d;
    END IF;
    IF changes IS NOT NULL THEN
        PERFORM pg_advisory_xact_lock(1869440354,1);
        INSERT INTO job_run_counts AS counted (state,count)
            SELECT key,value::bigint FROM jsonb_each_text(changes) ORDER BY key
            ON CONFLICT (state) DO UPDATE SET count=counted.count+excluded.count;
    END IF;
    RETURN NULL;
END;
$$;

CREATE FUNCTION public.keep_mira_message_files() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF TG_OP='UPDATE' AND OLD.attachment_ids=NEW.attachment_ids THEN RETURN NEW; END IF;
    UPDATE mira_attachments a SET work_run_id=NULL,work_job_id=NULL
    FROM mira_conversations c
    WHERE c.id=NEW.conversation_id AND c.owner=a.owner
      AND a.id IN (SELECT jsonb_array_elements_text(NEW.attachment_ids)::uuid)
      AND (a.work_run_id IS NOT NULL OR a.work_job_id IS NOT NULL);
    RETURN NEW;
END;
$$;

CREATE FUNCTION public.link_mira_reply_files() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE file_id text; reply_id text; reconciled_id text; file_time timestamptz;
BEGIN
    IF jsonb_array_length(NEW.attachment_ids)=0 THEN NEW.attachment_replies='{}'::jsonb; RETURN NEW; END IF;
    IF jsonb_array_length(NEW.parts)>0 THEN
        SELECT coalesce(jsonb_object_agg(key,CASE WHEN value=to_jsonb(NEW.id::text) THEN NEW.parts->0->'id' ELSE value END),'{}'::jsonb)
            INTO NEW.attachment_replies FROM jsonb_each(NEW.attachment_replies);
    END IF;
    reply_id=coalesce(NEW.parts->-1->>'id',NEW.id::text);
    FOR file_id IN SELECT jsonb_array_elements_text(NEW.attachment_ids) LOOP
        IF TG_OP='UPDATE' AND NEW.parts IS DISTINCT FROM OLD.parts AND jsonb_array_length(NEW.parts)>0 THEN
            SELECT created_at INTO file_time FROM mira_attachments WHERE id=file_id::uuid;
            SELECT value->>'id' INTO reconciled_id FROM jsonb_array_elements(NEW.parts) WITH ORDINALITY
                WHERE (value->>'createdAt')::timestamptz<=file_time ORDER BY ordinality DESC LIMIT 1;
            NEW.attachment_replies=jsonb_set(NEW.attachment_replies,ARRAY[file_id],to_jsonb(coalesce(reconciled_id,NEW.parts->0->>'id')));
        END IF;
        IF NOT NEW.attachment_replies ? file_id THEN
            NEW.attachment_replies=jsonb_set(NEW.attachment_replies,ARRAY[file_id],to_jsonb(reply_id));
        END IF;
    END LOOP;
    RETURN NEW;
END;
$$;

CREATE FUNCTION public.mira_task_board_fields() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        -- Deleted tasks retain their row and keep their number reserved.
        PERFORM pg_advisory_xact_lock(hashtextextended('mira:task-number:' || NEW.owner, 0));
        SELECT coalesce(max(task_number), 0) + 1 INTO NEW.task_number
            FROM mira_tasks WHERE owner = NEW.owner;
        IF NEW.status = 'done' THEN NEW.completed_at := clock_timestamp(); END IF;
    ELSIF NEW.status IS DISTINCT FROM OLD.status THEN
        NEW.completed_at := CASE WHEN NEW.status = 'done' THEN clock_timestamp() END;
    END IF;
    RETURN NEW;
END;
$$;

CREATE FUNCTION public.record_mira_work_note() RETURNS trigger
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

CREATE FUNCTION public.refresh_mira_message_replies() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF TG_OP = 'UPDATE' AND NEW.parts IS NOT DISTINCT FROM OLD.parts
        AND NEW.role = OLD.role AND NEW.conversation_id = OLD.conversation_id
        AND NEW.created_at = OLD.created_at THEN
        RETURN NEW;
    END IF;
    DELETE FROM mira_message_replies WHERE message_id = NEW.id;
    INSERT INTO mira_message_replies(id,message_id,conversation_id,"offset",end_offset,created_at,completed)
        SELECT (value->>'id')::uuid,NEW.id,NEW.conversation_id,(value->>'offset')::int,
            lead((value->>'offset')::int) OVER (ORDER BY ordinality),(value->>'createdAt')::timestamptz,
            coalesce(value->'completed'='true'::jsonb,false)
        FROM jsonb_array_elements(CASE WHEN jsonb_array_length(NEW.parts)>0
            THEN NEW.parts ELSE jsonb_build_array(jsonb_build_object('id',NEW.id,'offset',0,'createdAt',NEW.created_at)) END) WITH ORDINALITY;
    RETURN NEW;
END;
$$;

SET default_tablespace = '';

SET default_table_access_method = heap;

CREATE TABLE public.automation_accounts (
    id uuid NOT NULL,
    label text NOT NULL,
    capabilities jsonb NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    disabled_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);

CREATE TABLE public.automation_credentials (
    id uuid NOT NULL,
    account_id uuid NOT NULL,
    prefix text NOT NULL,
    digest text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    expires_at timestamp with time zone,
    revoked_at timestamp with time zone,
    last_used_at timestamp with time zone
);

CREATE TABLE public.automation_personal_owners (
    account_id uuid NOT NULL,
    owner uuid NOT NULL
);

CREATE TABLE public.availability_backfill (
    kind text NOT NULL,
    resource text NOT NULL,
    next_day integer NOT NULL,
    first_minute integer
);

CREATE TABLE public.availability_days (
    kind text NOT NULL,
    resource text NOT NULL,
    day integer NOT NULL,
    first_minute integer NOT NULL,
    observed bit(1440) NOT NULL,
    healthy bit(1440) NOT NULL
);

CREATE TABLE public.dashboard_notifications (
    id uuid NOT NULL,
    publication_order bigint NOT NULL,
    source text NOT NULL,
    source_key text NOT NULL,
    title text NOT NULL,
    message text NOT NULL,
    severity text NOT NULL,
    destination text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    recipient text,
    CONSTRAINT dashboard_notifications_destination CHECK (((destination IS NULL) OR (destination = ANY (ARRAY['jobs'::text, 'applications'::text, 'infrastructure'::text, 'alerts'::text, 'mira'::text, 'reports'::text, 'calendar'::text])))),
    CONSTRAINT dashboard_notifications_severity CHECK ((severity = ANY (ARRAY['info'::text, 'success'::text, 'warning'::text, 'error'::text])))
);

ALTER TABLE public.dashboard_notifications ALTER COLUMN publication_order ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.dashboard_notifications_publication_order_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);

CREATE TABLE public.homelab_domain_events (
    id uuid NOT NULL,
    owner text NOT NULL,
    stream text NOT NULL,
    "position" bigint NOT NULL,
    kind text NOT NULL,
    subject text NOT NULL,
    occurred_at timestamp with time zone DEFAULT clock_timestamp() NOT NULL
);

CREATE TABLE public.homelab_event_heads (
    owner text NOT NULL,
    stream text NOT NULL,
    "position" bigint NOT NULL
);

CREATE TABLE public.homelab_event_webhooks (
    id text NOT NULL,
    account_id uuid NOT NULL,
    credential_id uuid NOT NULL,
    owner text NOT NULL,
    stream text NOT NULL,
    url text NOT NULL,
    sealed_secret text NOT NULL,
    "position" bigint NOT NULL,
    expires_at timestamp with time zone NOT NULL,
    next_attempt timestamp with time zone DEFAULT now() NOT NULL,
    failures integer DEFAULT 0 NOT NULL,
    lease uuid,
    CONSTRAINT homelab_event_webhooks_position_check CHECK (("position" >= 0))
);

CREATE TABLE public.job_run_counts (
    state text NOT NULL,
    count bigint NOT NULL
);

CREATE TABLE public.job_runs (
    id uuid NOT NULL,
    action text NOT NULL,
    label text NOT NULL,
    resource_class text NOT NULL,
    state text NOT NULL,
    payload jsonb NOT NULL,
    fingerprint text NOT NULL,
    idempotency_key text NOT NULL,
    requested_by text NOT NULL,
    priority integer DEFAULT 0 NOT NULL,
    attempt integer DEFAULT 0 NOT NULL,
    attempt_limit integer NOT NULL,
    retry_safe boolean NOT NULL,
    timeout_ms integer NOT NULL,
    resource_keys text[] NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    available_at timestamp with time zone DEFAULT now() NOT NULL,
    started_at timestamp with time zone,
    finished_at timestamp with time zone,
    worker_id uuid,
    lease_token uuid,
    lease_expires_at timestamp with time zone,
    cancel_requested boolean DEFAULT false NOT NULL,
    message text,
    results jsonb DEFAULT '[]'::jsonb NOT NULL,
    CONSTRAINT job_runs_attempts CHECK (((attempt >= 0) AND ((attempt_limit >= 1) AND (attempt_limit <= 10)) AND (((timeout_ms >= 1000) AND (timeout_ms <= 3600000)) OR ((timeout_ms >= 3600001) AND (timeout_ms <= 604800000) AND (attempt_limit = 1) AND (NOT retry_safe))))),
    CONSTRAINT job_runs_state CHECK ((state = ANY (ARRAY['queued'::text, 'running'::text, 'succeeded'::text, 'failed'::text, 'timed_out'::text, 'cancelled'::text])))
);

CREATE TABLE public.job_schedules (
    id uuid NOT NULL,
    action text NOT NULL,
    enabled boolean DEFAULT true NOT NULL,
    schedule jsonb NOT NULL,
    disable_reason text,
    disabled_until timestamp with time zone,
    version integer DEFAULT 1 NOT NULL,
    next_run_at timestamp with time zone NOT NULL,
    CONSTRAINT job_schedules_disable_intent CHECK (((enabled AND (disable_reason IS NULL) AND (disabled_until IS NULL)) OR ((NOT enabled) AND (disable_reason IS NOT NULL) AND ((length(disable_reason) >= 1) AND (length(disable_reason) <= 1000)))))
);

CREATE TABLE public.mira_addressees (
    id uuid NOT NULL,
    owner text NOT NULL,
    conversation_id uuid NOT NULL,
    message_id uuid NOT NULL,
    agent uuid,
    "position" integer NOT NULL,
    source_computer text,
    state text DEFAULT 'pending'::text NOT NULL,
    run_id uuid,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT mira_addressees_state CHECK ((state = ANY (ARRAY['pending'::text, 'started'::text, 'stopped'::text])))
);

CREATE TABLE public.mira_agents (
    id uuid NOT NULL,
    owner text NOT NULL,
    name text NOT NULL,
    role text NOT NULL,
    instructions text NOT NULL,
    model text,
    effort text,
    version integer DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    may_change boolean DEFAULT false NOT NULL,
    may_edit_code boolean DEFAULT false NOT NULL,
    title text,
    color text,
    icon text,
    fallback_models jsonb DEFAULT '[]'::jsonb NOT NULL,
    flow_id uuid,
    CONSTRAINT mira_agents_fallback_models CHECK (((jsonb_typeof(fallback_models) = 'array'::text) AND (jsonb_array_length(fallback_models) <= 3)))
);

CREATE TABLE public.mira_attachments (
    id uuid NOT NULL,
    owner text NOT NULL,
    name text NOT NULL,
    media_type text NOT NULL,
    bytes integer NOT NULL,
    sha256 text NOT NULL,
    ready_at timestamp with time zone,
    purged_at timestamp with time zone,
    deleted_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    purge_retry_at timestamp with time zone,
    work_run_id uuid,
    work_job_id uuid,
    CONSTRAINT mira_attachments_size CHECK (((bytes >= 1) AND (bytes <= 26214400)))
);

CREATE TABLE public.mira_audit (
    id uuid NOT NULL,
    owner text NOT NULL,
    actor text NOT NULL,
    action text NOT NULL,
    target text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);

CREATE TABLE public.mira_automations (
    id uuid NOT NULL,
    owner text NOT NULL,
    title text NOT NULL,
    prompt text NOT NULL,
    kind text NOT NULL,
    delivery text DEFAULT 'changes'::text NOT NULL,
    schedule jsonb NOT NULL,
    budget_seconds integer NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    next_run_at timestamp with time zone,
    deleted_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    settings jsonb DEFAULT '{"model": null, "effort": null, "serviceTier": null}'::jsonb NOT NULL,
    fallback_models jsonb DEFAULT '[]'::jsonb NOT NULL,
    CONSTRAINT mira_automations_budget CHECK (((budget_seconds >= 30) AND (budget_seconds <= 3600))),
    CONSTRAINT mira_automations_delivery CHECK ((delivery = ANY (ARRAY['reports'::text, 'changes'::text, 'silent'::text]))),
    CONSTRAINT mira_automations_fallback_models CHECK (((jsonb_typeof(fallback_models) = 'array'::text) AND (jsonb_array_length(fallback_models) <= 3)))
);

CREATE TABLE public.mira_browser_access (
    id uuid NOT NULL,
    owner text NOT NULL,
    run_id uuid,
    run_lease uuid,
    controls jsonb NOT NULL,
    mode text NOT NULL,
    policy jsonb,
    state text DEFAULT 'pending'::text NOT NULL,
    host_token uuid,
    claimed_at timestamp with time zone,
    closed_at timestamp with time zone,
    expires_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    profile_id uuid,
    download_origin text,
    download_approval uuid,
    retained boolean DEFAULT false NOT NULL,
    conversation_id uuid NOT NULL,
    slept boolean DEFAULT false NOT NULL,
    CONSTRAINT mira_browser_access_duration CHECK (((expires_at IS NULL) OR (expires_at > created_at))),
    CONSTRAINT mira_browser_access_mode CHECK ((mode = ANY (ARRAY['view'::text, 'control'::text]))),
    CONSTRAINT mira_browser_access_policy_size CHECK (((policy IS NULL) OR (octet_length((policy)::text) <= 131072))),
    CONSTRAINT mira_browser_access_state CHECK ((((state = 'pending'::text) AND (host_token IS NULL) AND (claimed_at IS NULL) AND (closed_at IS NULL) AND (policy IS NOT NULL)) OR ((state = 'active'::text) AND (host_token IS NOT NULL) AND (claimed_at IS NOT NULL) AND (closed_at IS NULL) AND (policy IS NOT NULL)) OR ((state = 'stopping'::text) AND (host_token IS NOT NULL) AND (claimed_at IS NOT NULL) AND (closed_at IS NULL) AND (policy IS NULL)) OR ((state = 'closed'::text) AND (closed_at IS NOT NULL) AND (policy IS NULL))))
);

CREATE TABLE public.mira_browser_commands (
    id uuid NOT NULL,
    owner text NOT NULL,
    access_id uuid NOT NULL,
    run_id uuid NOT NULL,
    run_lease uuid NOT NULL,
    process_id uuid,
    process_token uuid,
    method text NOT NULL,
    state text DEFAULT 'queued'::text NOT NULL,
    payload jsonb,
    result jsonb,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    expires_at timestamp with time zone NOT NULL,
    claimed_at timestamp with time zone,
    finished_at timestamp with time zone,
    CONSTRAINT mira_browser_commands_binding CHECK ((((process_id IS NULL) AND (process_token IS NULL) AND (state = ANY (ARRAY['queued'::text, 'refused'::text, 'unknown'::text]))) OR ((process_id IS NOT NULL) AND (process_token IS NOT NULL) AND (state <> 'queued'::text)))),
    CONSTRAINT mira_browser_commands_duration CHECK (((expires_at > created_at) AND (expires_at <= (created_at + '00:01:40'::interval)))),
    CONSTRAINT mira_browser_commands_method CHECK ((method = ANY (ARRAY['observe'::text, 'navigate'::text, 'act'::text, 'tabs'::text, 'save_attachment'::text]))),
    CONSTRAINT mira_browser_commands_payload CHECK ((((state = 'queued'::text) AND (payload IS NOT NULL) AND (result IS NULL)) OR ((state = 'claimed'::text) AND (payload IS NULL) AND (result IS NULL)) OR ((state = 'completed'::text) AND (payload IS NULL) AND (result IS NOT NULL)) OR ((state = ANY (ARRAY['consumed'::text, 'refused'::text, 'unknown'::text])) AND (payload IS NULL) AND (result IS NULL)))),
    CONSTRAINT mira_browser_commands_size CHECK ((((payload IS NULL) OR (octet_length((payload)::text) <= 32768)) AND ((result IS NULL) OR (octet_length((result)::text) <= 4194304)))),
    CONSTRAINT mira_browser_commands_state CHECK ((state = ANY (ARRAY['queued'::text, 'claimed'::text, 'completed'::text, 'consumed'::text, 'refused'::text, 'unknown'::text])))
);

CREATE TABLE public.mira_browser_consoles (
    access_id uuid NOT NULL,
    controller text DEFAULT 'mira'::text NOT NULL,
    epoch uuid NOT NULL,
    attempts jsonb DEFAULT '[]'::jsonb NOT NULL,
    command_id uuid,
    state text DEFAULT 'idle'::text NOT NULL,
    method text,
    payload jsonb,
    expires_at timestamp with time zone,
    frame jsonb,
    frame_at timestamp with time zone,
    file_frame jsonb,
    file_frame_at timestamp with time zone,
    CONSTRAINT mira_browser_console_controller CHECK ((controller = ANY (ARRAY['mira'::text, 'human'::text]))),
    CONSTRAINT mira_browser_console_file_frame CHECK (((file_frame IS NULL) = (file_frame_at IS NULL))),
    CONSTRAINT mira_browser_console_file_size CHECK (((file_frame IS NULL) OR ((jsonb_typeof(file_frame) = 'object'::text) AND (octet_length((file_frame)::text) <= 65536)))),
    CONSTRAINT mira_browser_console_frame CHECK (((frame IS NULL) = (frame_at IS NULL))),
    CONSTRAINT mira_browser_console_size CHECK ((((payload IS NULL) OR (octet_length((payload)::text) <= 32768)) AND ((frame IS NULL) OR (octet_length((frame)::text) <= 4194304)) AND (jsonb_typeof(attempts) = 'array'::text) AND (jsonb_array_length(attempts) <= 128))),
    CONSTRAINT mira_browser_console_state CHECK ((((state = 'idle'::text) AND (payload IS NULL) AND (method IS NULL) AND (expires_at IS NULL)) OR ((state = ANY (ARRAY['queued'::text, 'claimed'::text])) AND (command_id IS NOT NULL) AND (method IS NOT NULL) AND ((method = ANY (ARRAY['observe'::text, 'tabs'::text, 'upload'::text, 'download'::text])) OR ((controller = 'human'::text) AND (method = ANY (ARRAY['navigate'::text, 'act'::text])))) AND (expires_at IS NOT NULL) AND (((state = 'queued'::text) AND (payload IS NOT NULL)) OR ((state = 'claimed'::text) AND (payload IS NULL))))))
);

CREATE TABLE public.mira_browser_processes (
    id uuid NOT NULL,
    access_id uuid NOT NULL,
    host_id uuid NOT NULL,
    image_id text,
    lease_token uuid NOT NULL,
    lease_expires_at timestamp with time zone NOT NULL,
    phase text DEFAULT 'reserved'::text NOT NULL,
    state text DEFAULT 'active'::text NOT NULL,
    container_id text,
    cleanup_evidence text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    removed_at timestamp with time zone,
    network_id text,
    desktop_connection_id uuid,
    CONSTRAINT mira_browser_process_image CHECK ((((desktop_connection_id IS NOT NULL) AND (image_id IS NULL)) OR ((desktop_connection_id IS NULL) AND (image_id IS NOT NULL) AND (image_id ~ '^sha256:[a-f0-9]{64}$'::text)))),
    CONSTRAINT mira_browser_process_network_id CHECK (((network_id IS NULL) OR (network_id ~ '^[a-f0-9]{64}$'::text))),
    CONSTRAINT mira_browser_process_phase CHECK ((((desktop_connection_id IS NOT NULL) AND (container_id IS NULL) AND (network_id IS NULL) AND (phase = ANY (ARRAY['reserved'::text, 'created'::text]))) OR ((desktop_connection_id IS NULL) AND (((phase = ANY (ARRAY['reserved'::text, 'creating'::text, 'rejected'::text])) AND (container_id IS NULL) AND ((phase <> 'rejected'::text) OR (state <> 'active'::text))) OR ((phase = 'created'::text) AND (container_id IS NOT NULL) AND (container_id ~ '^[a-f0-9]{64}$'::text)))))),
    CONSTRAINT mira_browser_process_state CHECK ((((state = ANY (ARRAY['active'::text, 'cleanup'::text])) AND (removed_at IS NULL) AND (cleanup_evidence IS NULL)) OR ((state = 'removed'::text) AND (removed_at IS NOT NULL) AND (cleanup_evidence IS NOT NULL) AND (((desktop_connection_id IS NOT NULL) AND (cleanup_evidence = 'device-fenced'::text)) OR ((desktop_connection_id IS NULL) AND (((phase = 'reserved'::text) AND (cleanup_evidence = 'not-created'::text)) OR ((phase = 'rejected'::text) AND (cleanup_evidence = 'rejected'::text)) OR ((phase = 'created'::text) AND (cleanup_evidence = ANY (ARRAY['removed'::text, 'absent'::text])))))))))
);

CREATE TABLE public.mira_browser_profiles (
    id uuid NOT NULL,
    owner text NOT NULL,
    name text NOT NULL,
    origins jsonb NOT NULL,
    host_id uuid,
    state text DEFAULT 'active'::text NOT NULL,
    quota_slot integer,
    snapshot text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    home_network boolean DEFAULT false NOT NULL,
    CONSTRAINT mira_browser_profiles_name CHECK (((length(name) >= 1) AND (length(name) <= 80))),
    CONSTRAINT mira_browser_profiles_origins CHECK (((jsonb_typeof(origins) = 'array'::text) AND ((jsonb_array_length(origins) >= 1) AND (jsonb_array_length(origins) <= 16)) AND (octet_length((origins)::text) <= 65536))),
    CONSTRAINT mira_browser_profiles_state CHECK ((state = ANY (ARRAY['active'::text, 'deleting'::text, 'deleted'::text]))),
    CONSTRAINT mira_browser_profiles_storage CHECK ((((state = 'deleted'::text) AND (quota_slot IS NULL) AND (snapshot IS NULL)) OR ((state <> 'deleted'::text) AND ((quota_slot >= 0) AND (quota_slot <= 15)) AND (quota_slot IS NOT NULL) AND ((snapshot IS NULL) OR ((host_id IS NOT NULL) AND (octet_length(snapshot) <= 26214400))))))
);

CREATE TABLE public.mira_browser_workspaces (
    conversation_id uuid NOT NULL,
    host_binding text NOT NULL,
    tabs jsonb NOT NULL
);

CREATE TABLE public.mira_calendar_events (
    id uuid NOT NULL,
    owner text NOT NULL,
    title text NOT NULL,
    notes text NOT NULL,
    location text NOT NULL,
    all_day boolean NOT NULL,
    starts_at timestamp with time zone NOT NULL,
    ends_at timestamp with time zone NOT NULL,
    created_by text NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    operator_reminder_at timestamp with time zone,
    operator_reminded_at timestamp with time zone,
    mira_reminder_at timestamp with time zone,
    mira_reminder_until timestamp with time zone,
    mira_reminder_run_id uuid,
    time_zone text,
    CONSTRAINT mira_calendar_creator CHECK ((created_by = ANY (ARRAY['operator'::text, 'mira'::text]))),
    CONSTRAINT mira_calendar_interval CHECK ((ends_at > starts_at))
);

CREATE TABLE public.mira_channel_members (
    channel_id uuid NOT NULL,
    agent_id uuid NOT NULL
);

CREATE TABLE public.mira_channels (
    id uuid NOT NULL,
    owner text NOT NULL,
    name text NOT NULL,
    purpose text NOT NULL,
    leader uuid,
    version integer DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);

CREATE TABLE public.mira_chat_inputs (
    id uuid NOT NULL,
    owner text NOT NULL,
    conversation_id uuid NOT NULL,
    run_id uuid NOT NULL,
    request_key text NOT NULL,
    request_hash text NOT NULL,
    state text DEFAULT 'pending'::text NOT NULL,
    lease_token uuid,
    next_attempt_at timestamp with time zone DEFAULT now() NOT NULL,
    source_computer text,
    handoff boolean DEFAULT false NOT NULL,
    ceiling_conversation_id uuid,
    step_number smallint,
    step_label text,
    CONSTRAINT mira_chat_inputs_state CHECK ((state = ANY (ARRAY['pending'::text, 'sending'::text, 'delivered'::text, 'continued'::text, 'stopped'::text]))),
    CONSTRAINT mira_chat_inputs_step CHECK ((((step_number IS NULL) AND (step_label IS NULL)) OR ((NOT handoff) AND (step_number IS NOT NULL) AND ((step_number >= 1) AND (step_number <= 32)) AND (step_label IS NOT NULL) AND ((length(step_label) >= 1) AND (length(step_label) <= 240)))))
);

CREATE TABLE public.mira_chatgpt_login (
    id integer DEFAULT 1 NOT NULL,
    request_id uuid NOT NULL,
    owner text NOT NULL,
    state text NOT NULL,
    worker_id uuid,
    verification_url text,
    user_code text,
    message text,
    expires_at timestamp with time zone NOT NULL,
    CONSTRAINT mira_chatgpt_login_singleton CHECK ((id = 1)),
    CONSTRAINT mira_chatgpt_login_state CHECK ((state = ANY (ARRAY['requested'::text, 'starting'::text, 'waiting'::text, 'completed'::text, 'failed'::text, 'cancelled'::text])))
);

CREATE TABLE public.mira_code_jobs (
    id uuid NOT NULL,
    owner text NOT NULL,
    conversation_id uuid,
    task_id uuid,
    binding jsonb NOT NULL,
    binding_hash text NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    content jsonb NOT NULL,
    content_hash text NOT NULL,
    state text DEFAULT 'draft'::text NOT NULL,
    phase text DEFAULT 'idle'::text NOT NULL,
    cleanup text DEFAULT 'not_needed'::text NOT NULL,
    outcome text,
    cancel_requested boolean DEFAULT false NOT NULL,
    approved_at timestamp with time zone,
    control_version integer,
    started_at timestamp with time zone,
    deadline timestamp with time zone,
    lease_token uuid,
    lease_expires_at timestamp with time zone,
    retry_at timestamp with time zone,
    exit_code integer,
    stdout text DEFAULT ''::text NOT NULL,
    stderr text DEFAULT ''::text NOT NULL,
    output text DEFAULT ''::text NOT NULL,
    files jsonb DEFAULT '[]'::jsonb NOT NULL,
    message text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    local_container_id text,
    local_creation_settled boolean DEFAULT false NOT NULL,
    approval_run_id uuid,
    source_receipt_id uuid,
    CONSTRAINT mira_code_jobs_cleanup CHECK ((cleanup = ANY (ARRAY['not_needed'::text, 'pending'::text, 'confirmed'::text]))),
    CONSTRAINT mira_code_jobs_logs CHECK ((((octet_length(stdout) + octet_length(stderr)) + octet_length(output)) <= 131072)),
    CONSTRAINT mira_code_jobs_outcome CHECK (((outcome IS NULL) OR (outcome = ANY (ARRAY['completed'::text, 'failed'::text, 'cancelled'::text, 'needs_attention'::text])))),
    CONSTRAINT mira_code_jobs_state CHECK ((state = ANY (ARRAY['draft'::text, 'queued'::text, 'running'::text, 'completed'::text, 'failed'::text, 'cancelled'::text, 'needs_attention'::text]))),
    CONSTRAINT mira_code_jobs_version CHECK ((version > 0)),
    CONSTRAINT mira_code_local_receipt CHECK (((local_container_id IS NULL) OR (local_container_id ~ '^[a-f0-9]{64}$'::text)))
);

CREATE TABLE public.mira_code_publications (
    id uuid NOT NULL,
    owner text NOT NULL,
    conversation_id uuid,
    check_id uuid,
    binding_hash text NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    state text DEFAULT 'draft'::text NOT NULL,
    content jsonb NOT NULL,
    content_hash text NOT NULL,
    approved_version integer,
    approved_by text,
    approved_at timestamp with time zone,
    control_version integer,
    attempt_token uuid,
    started_at timestamp with time zone,
    authored_at text,
    phase text,
    branch text,
    tree text,
    commit text,
    number integer,
    observation jsonb,
    inspection_requested boolean DEFAULT false NOT NULL,
    inspection_token uuid,
    inspection_started_at timestamp with time zone,
    observed_at timestamp with time zone,
    message text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    approval_run_id uuid,
    CONSTRAINT mira_code_approval CHECK (((state <> ALL (ARRAY['queued'::text, 'publishing'::text, 'published'::text, 'needs_attention'::text])) OR ((approved_version IS NOT NULL) AND (approved_by IS NOT NULL) AND (approved_at IS NOT NULL) AND (control_version IS NOT NULL)))),
    CONSTRAINT mira_code_check_reference CHECK (((check_id IS NOT NULL) OR (state = ANY (ARRAY['published'::text, 'cancelled'::text])))),
    CONSTRAINT mira_code_state CHECK ((state = ANY (ARRAY['draft'::text, 'queued'::text, 'publishing'::text, 'published'::text, 'needs_attention'::text, 'cancelled'::text]))),
    CONSTRAINT mira_code_version CHECK ((version >= 1))
);

CREATE TABLE public.mira_computer_access (
    id uuid NOT NULL,
    owner text NOT NULL,
    computer_id uuid NOT NULL,
    computer_version integer NOT NULL,
    connection_id uuid NOT NULL,
    run_id uuid NOT NULL,
    run_lease uuid NOT NULL,
    controls jsonb NOT NULL,
    mode text NOT NULL,
    state text DEFAULT 'pending'::text NOT NULL,
    target_id uuid,
    expires_at timestamp with time zone NOT NULL,
    accepted_at timestamp with time zone,
    stopped_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    keep_open boolean DEFAULT false NOT NULL,
    scope text DEFAULT 'window'::text NOT NULL,
    CONSTRAINT mira_computer_access_duration CHECK (((expires_at > created_at) AND (keep_open OR (expires_at <= (created_at + '00:05:00'::interval))))),
    CONSTRAINT mira_computer_access_mode CHECK ((mode = ANY (ARRAY['view'::text, 'control'::text]))),
    CONSTRAINT mira_computer_access_scope CHECK ((scope = ANY (ARRAY['window'::text, 'desktop'::text, 'displays'::text]))),
    CONSTRAINT mira_computer_access_state CHECK ((((state = 'pending'::text) AND (target_id IS NULL) AND (accepted_at IS NULL) AND (stopped_at IS NULL)) OR ((state = 'active'::text) AND (target_id IS NOT NULL) AND (accepted_at IS NOT NULL) AND (stopped_at IS NULL)) OR ((state = 'stopped'::text) AND (stopped_at IS NOT NULL))))
);

CREATE TABLE public.mira_computer_commands (
    id uuid NOT NULL,
    owner text NOT NULL,
    access_id uuid NOT NULL,
    run_id uuid NOT NULL,
    run_lease uuid NOT NULL,
    connection_id uuid NOT NULL,
    target_id uuid NOT NULL,
    action text NOT NULL,
    state text DEFAULT 'queued'::text NOT NULL,
    payload jsonb,
    result jsonb,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    expires_at timestamp with time zone NOT NULL,
    claimed_at timestamp with time zone,
    finished_at timestamp with time zone,
    observation_id uuid,
    CONSTRAINT mira_computer_commands_action CHECK ((action = ANY (ARRAY['observe'::text, 'click'::text, 'click_element'::text, 'type'::text]))),
    CONSTRAINT mira_computer_commands_duration CHECK (((expires_at > created_at) AND (expires_at <= (created_at + '00:00:15'::interval)))),
    CONSTRAINT mira_computer_commands_payload CHECK ((((state = 'queued'::text) AND (payload IS NOT NULL) AND (result IS NULL)) OR ((state = 'claimed'::text) AND (payload IS NULL) AND (result IS NULL)) OR ((state = 'completed'::text) AND (payload IS NULL) AND (result IS NOT NULL)) OR ((state = ANY (ARRAY['consumed'::text, 'refused'::text, 'unknown'::text])) AND (payload IS NULL) AND (result IS NULL)))),
    CONSTRAINT mira_computer_commands_size CHECK ((((payload IS NULL) OR (octet_length((payload)::text) <= 32768)) AND ((result IS NULL) OR (octet_length((result)::text) <= 3145728)))),
    CONSTRAINT mira_computer_commands_state CHECK ((state = ANY (ARRAY['queued'::text, 'claimed'::text, 'completed'::text, 'consumed'::text, 'refused'::text, 'unknown'::text])))
);

CREATE TABLE public.mira_computers (
    id uuid NOT NULL,
    owner text NOT NULL,
    label text NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    state text NOT NULL,
    pair_digest text,
    credential_digest text,
    installation_id uuid,
    platform text,
    companion_version text,
    paired_at timestamp with time zone,
    expires_at timestamp with time zone NOT NULL,
    connection_id uuid,
    connection_expires_at timestamp with time zone,
    sequence integer DEFAULT 0 NOT NULL,
    last_seen_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT mira_computers_connection CHECK ((((connection_id IS NULL) AND (connection_expires_at IS NULL)) OR ((state = 'paired'::text) AND (connection_id IS NOT NULL) AND (connection_expires_at IS NOT NULL)))),
    CONSTRAINT mira_computers_credential_state CHECK ((((state = 'pending'::text) AND (pair_digest IS NOT NULL) AND (credential_digest IS NULL) AND (paired_at IS NULL)) OR ((state = 'paired'::text) AND (pair_digest IS NULL) AND (credential_digest IS NOT NULL) AND (paired_at IS NOT NULL) AND (installation_id IS NOT NULL) AND (platform IS NOT NULL)) OR ((state = 'revoked'::text) AND (pair_digest IS NULL) AND (credential_digest IS NULL)))),
    CONSTRAINT mira_computers_label CHECK (((length(label) >= 1) AND (length(label) <= 80))),
    CONSTRAINT mira_computers_platform CHECK (((platform IS NULL) OR (platform = ANY (ARRAY['win32'::text, 'linux'::text, 'darwin'::text])))),
    CONSTRAINT mira_computers_version CHECK (((version > 0) AND (sequence >= 0)))
);

CREATE TABLE public.mira_control_windows (
    owner text NOT NULL,
    key text NOT NULL,
    version integer NOT NULL,
    started_at timestamp with time zone NOT NULL,
    ended_at timestamp with time zone
);

CREATE TABLE public.mira_conversations (
    id uuid NOT NULL,
    owner text NOT NULL,
    title text NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    provider_thread text,
    archived_at timestamp with time zone,
    deleted_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    settings jsonb DEFAULT '{"model": null, "effort": null, "serviceTier": null}'::jsonb NOT NULL,
    provider_context_ready boolean DEFAULT false NOT NULL,
    provider_purge_retry_at timestamp with time zone,
    provider_policy_hash text,
    provider_retired_threads jsonb DEFAULT '[]'::jsonb NOT NULL,
    parent_run_id uuid,
    summary text,
    summary_through uuid,
    channel_id uuid,
    depth smallint DEFAULT 0 NOT NULL,
    reported_at timestamp with time zone,
    read_through uuid,
    flow_run_id uuid,
    CONSTRAINT mira_conversations_depth CHECK (depth BETWEEN 0 AND 3 AND (depth = 0) = (parent_run_id IS NULL))
);

CREATE TABLE public.mira_event_deliveries (
    event_id uuid NOT NULL,
    automation_id uuid NOT NULL,
    state text DEFAULT 'pending'::text NOT NULL,
    run_id uuid,
    next_attempt_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT mira_events_delivery_state CHECK ((state = ANY (ARRAY['pending'::text, 'dispatched'::text, 'skipped'::text])))
);

CREATE TABLE public.mira_events (
    id uuid NOT NULL,
    owner text NOT NULL,
    kind text NOT NULL,
    source_key text NOT NULL,
    reference text NOT NULL,
    task_id uuid,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    received_at timestamp with time zone DEFAULT now() NOT NULL,
    eligibility_at timestamp with time zone
);

CREATE TABLE public.mira_flow_runs (
    id uuid NOT NULL,
    owner text NOT NULL,
    parent_run_id uuid NOT NULL,
    flow_id uuid NOT NULL,
    version integer NOT NULL,
    direct boolean NOT NULL,
    state text NOT NULL,
    details jsonb NOT NULL,
    requires_review boolean DEFAULT false NOT NULL,
    edits_sha256 text,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT mira_flow_runs_edits_sha256_check CHECK ((edits_sha256 ~ '^[a-f0-9]{64}$'::text)),
    CONSTRAINT mira_flow_runs_state_check CHECK ((state = ANY (ARRAY['working'::text, 'reviewing'::text, 'completed'::text, 'blocked'::text, 'interrupted'::text])))
);

CREATE TABLE public.mira_flows (
    id uuid NOT NULL,
    owner text NOT NULL,
    name text NOT NULL,
    steps jsonb NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    CONSTRAINT mira_flows_name_check CHECK (((length(name) >= 1) AND (length(name) <= 64))),
    CONSTRAINT mira_flows_steps_check CHECK (((jsonb_typeof(steps) = 'array'::text) AND ((jsonb_array_length(steps) >= 2) AND (jsonb_array_length(steps) <= 24))))
);

CREATE TABLE public.mira_git_links (
    id uuid NOT NULL,
    owner text NOT NULL,
    conversation_id uuid,
    task_id uuid,
    number integer NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT mira_git_links_check CHECK ((num_nonnulls(conversation_id, task_id) = 1)),
    CONSTRAINT mira_git_links_number_check CHECK ((number > 0))
);

CREATE UNLOGGED TABLE public.mira_git_reads (
    id uuid NOT NULL,
    owner text NOT NULL,
    binding_hash text NOT NULL,
    control_version integer NOT NULL,
    number integer NOT NULL,
    page integer NOT NULL,
    created_at timestamp with time zone DEFAULT clock_timestamp() NOT NULL,
    started_at timestamp with time zone,
    finished_at timestamp with time zone,
    result jsonb,
    CONSTRAINT mira_git_reads_number_check CHECK ((number > 0)),
    CONSTRAINT mira_git_reads_page_check CHECK (((page >= 1) AND (page <= 100))),
    CONSTRAINT mira_git_reads_result_check CHECK (((result IS NULL) OR (octet_length((result)::text) <= 1048576)))
);

CREATE TABLE public.mira_improvement_grants (
    automation_id uuid NOT NULL,
    owner text NOT NULL,
    enabled boolean DEFAULT false NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    automation_version integer NOT NULL,
    binding_hash text,
    approved_by text NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);

CREATE TABLE public.mira_improvements (
    id uuid NOT NULL,
    owner text NOT NULL,
    run_id uuid NOT NULL,
    conversation_id uuid NOT NULL,
    automation_id uuid NOT NULL,
    grant_version integer NOT NULL,
    binding_hash text NOT NULL,
    automation_control integer NOT NULL,
    autonomy_control integer NOT NULL,
    policy_version integer NOT NULL,
    code_control integer NOT NULL,
    github_control integer NOT NULL,
    state text DEFAULT 'queued'::text NOT NULL,
    content jsonb NOT NULL,
    content_hash text NOT NULL,
    check_hash text,
    publication_hash text,
    lease_token uuid,
    lease_expires_at timestamp with time zone,
    message text,
    report_id uuid,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT mira_improvements_state CHECK ((state = ANY (ARRAY['queued'::text, 'checking'::text, 'publishing'::text, 'published'::text, 'failed'::text, 'cancelled'::text, 'needs_attention'::text])))
);

CREATE TABLE public.mira_integration_receivers (
    key text NOT NULL,
    binding_hash text,
    heartbeat_at timestamp with time zone DEFAULT now() NOT NULL
);

CREATE TABLE public.mira_integration_state (
    owner text NOT NULL,
    key text NOT NULL,
    binding text NOT NULL,
    control_version integer NOT NULL,
    started_at timestamp with time zone NOT NULL,
    completed_through timestamp with time zone NOT NULL,
    window_end timestamp with time zone,
    cursor text,
    event_anchor text,
    window_head text,
    pending_scans jsonb DEFAULT '[]'::jsonb NOT NULL,
    lease_token uuid,
    lease_expires_at timestamp with time zone,
    next_attempt_at timestamp with time zone NOT NULL,
    last_success_at timestamp with time zone,
    message text,
    heartbeat_at timestamp with time zone DEFAULT now() NOT NULL
);

CREATE TABLE public.mira_mail_drafts (
    id uuid NOT NULL,
    owner text NOT NULL,
    conversation_id uuid,
    inbox_id text NOT NULL,
    binding_hash text NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    state text DEFAULT 'draft'::text NOT NULL,
    content jsonb NOT NULL,
    content_hash text NOT NULL,
    approved_version integer,
    approved_by text,
    approved_at timestamp with time zone,
    control_version integer,
    attempt_token uuid,
    started_at timestamp with time zone,
    provider_message_id text,
    provider_thread_id text,
    message text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    retry_after timestamp with time zone,
    approval_run_id uuid,
    CONSTRAINT mira_mail_drafts_approval CHECK (((state <> ALL (ARRAY['queued'::text, 'sending'::text, 'sent'::text, 'needs_attention'::text])) OR ((approved_version IS NOT NULL) AND (approved_by IS NOT NULL) AND (approved_at IS NOT NULL) AND (control_version IS NOT NULL)))),
    CONSTRAINT mira_mail_drafts_state CHECK ((state = ANY (ARRAY['draft'::text, 'queued'::text, 'sending'::text, 'sent'::text, 'needs_attention'::text, 'cancelled'::text]))),
    CONSTRAINT mira_mail_drafts_version CHECK ((version >= 1))
);

CREATE TABLE public.mira_mail_intake (
    owner text NOT NULL,
    skipped_through timestamp with time zone NOT NULL
);

CREATE TABLE public.mira_memory (
    id uuid NOT NULL,
    owner text NOT NULL,
    title text NOT NULL,
    content text NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    general boolean DEFAULT false NOT NULL,
    deleted_at timestamp with time zone,
    source_run uuid,
    used_at timestamp with time zone
);

CREATE TABLE public.mira_memory_chunks (
    memory_id uuid NOT NULL,
    ordinal integer NOT NULL,
    owner text NOT NULL,
    version integer NOT NULL,
    title text NOT NULL,
    content text NOT NULL,
    words tsvector GENERATED ALWAYS AS ((((((setweight(to_tsvector('simple'::regconfig, title), 'A'::"char") || setweight(to_tsvector('norwegian'::regconfig, title), 'A'::"char")) || setweight(to_tsvector('english'::regconfig, title), 'A'::"char")) || setweight(to_tsvector('simple'::regconfig, content), 'C'::"char")) || setweight(to_tsvector('norwegian'::regconfig, content), 'C'::"char")) || setweight(to_tsvector('english'::regconfig, content), 'C'::"char"))) STORED NOT NULL,
    model text,
    embedding vectors.halfvec(1536)
);

CREATE TABLE public.mira_message_reactions (
    id uuid NOT NULL,
    conversation_id uuid NOT NULL,
    message_id uuid NOT NULL,
    reply_id uuid NOT NULL,
    reactor text NOT NULL,
    agent_id uuid,
    emoji text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT mira_message_reactions_agent CHECK (((reactor = 'agent'::text) = (agent_id IS NOT NULL))),
    CONSTRAINT mira_message_reactions_emoji CHECK (((length(emoji) >= 1) AND (length(emoji) <= 16))),
    CONSTRAINT mira_message_reactions_reactor CHECK ((reactor = ANY (ARRAY['operator'::text, 'mira'::text, 'agent'::text])))
);

CREATE TABLE public.mira_message_replies (
    id uuid NOT NULL,
    message_id uuid NOT NULL,
    conversation_id uuid NOT NULL,
    "offset" integer NOT NULL,
    end_offset integer,
    created_at timestamp with time zone NOT NULL,
    completed boolean DEFAULT false NOT NULL,
    CONSTRAINT mira_message_replies_offsets CHECK ((("offset" >= 0) AND ((end_offset IS NULL) OR (end_offset >= "offset"))))
);

CREATE TABLE public.mira_messages (
    id uuid NOT NULL,
    conversation_id uuid NOT NULL,
    role text NOT NULL,
    content text DEFAULT ''::text NOT NULL,
    state text NOT NULL,
    attachment_ids jsonb DEFAULT '[]'::jsonb NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    parts jsonb DEFAULT '[]'::jsonb NOT NULL,
    attachment_replies jsonb DEFAULT '{}'::jsonb NOT NULL,
    sender text,
    suggestion text,
    work_context jsonb,
    CONSTRAINT mira_messages_check CHECK (((work_context IS NULL) OR ((role = 'user'::text) AND (jsonb_typeof(work_context) = 'object'::text)))),
    CONSTRAINT mira_messages_length CHECK ((length(content) <= 256000)),
    CONSTRAINT mira_messages_role CHECK ((role = ANY (ARRAY['user'::text, 'assistant'::text]))),
    CONSTRAINT mira_messages_state CHECK ((state = ANY (ARRAY['queued'::text, 'streaming'::text, 'completed'::text, 'interrupted'::text, 'failed'::text]))),
    CONSTRAINT mira_messages_suggestion_length CHECK ((length(suggestion) <= 500))
);

CREATE TABLE public.mira_notice_state (
    owner text NOT NULL,
    key text NOT NULL,
    fingerprint text NOT NULL
);

CREATE TABLE public.mira_progress (
    id uuid NOT NULL,
    task_id uuid NOT NULL,
    actor text NOT NULL,
    content text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    revision uuid,
    edited_at timestamp with time zone,
    CONSTRAINT mira_progress_edited_comment CHECK (((edited_at IS NULL) OR ((revision IS NOT NULL) AND (revision <> id))))
);

CREATE TABLE public.mira_publications (
    id uuid NOT NULL,
    owner text NOT NULL,
    conversation_id uuid,
    account_id text NOT NULL,
    binding_hash text NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    state text DEFAULT 'draft'::text NOT NULL,
    content jsonb NOT NULL,
    content_hash text NOT NULL,
    approved_version integer,
    approved_by text,
    approved_at timestamp with time zone,
    control_version integer,
    attempt_token uuid,
    retry_after timestamp with time zone,
    started_at timestamp with time zone,
    phase text,
    slug text,
    provider_version_id text,
    message text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    approval_run_id uuid,
    CONSTRAINT mira_publications_approval CHECK (((state <> ALL (ARRAY['queued'::text, 'publishing'::text, 'published'::text, 'needs_attention'::text])) OR ((approved_version IS NOT NULL) AND (approved_by IS NOT NULL) AND (approved_at IS NOT NULL) AND (control_version IS NOT NULL)))),
    CONSTRAINT mira_publications_state CHECK ((state = ANY (ARRAY['draft'::text, 'queued'::text, 'publishing'::text, 'published'::text, 'needs_attention'::text, 'cancelled'::text]))),
    CONSTRAINT mira_publications_version CHECK ((version >= 1))
);

CREATE TABLE public.mira_reports (
    id uuid NOT NULL,
    owner text NOT NULL,
    title text NOT NULL,
    kind text NOT NULL,
    markdown text NOT NULL,
    run_id uuid,
    task_id uuid,
    version integer DEFAULT 1 NOT NULL,
    archived_at timestamp with time zone,
    deleted_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);

CREATE TABLE public.mira_runs (
    id uuid NOT NULL,
    owner text NOT NULL,
    request_key text NOT NULL,
    request_hash text NOT NULL,
    conversation_id uuid NOT NULL,
    user_message_id uuid NOT NULL,
    assistant_message_id uuid NOT NULL,
    task_id uuid,
    automation_id uuid,
    state text NOT NULL,
    priority integer NOT NULL,
    lane text,
    manual boolean DEFAULT false NOT NULL,
    budget_seconds integer NOT NULL,
    worker_id uuid,
    lease_token uuid,
    lease_expires_at timestamp with time zone,
    cancel_requested boolean DEFAULT false NOT NULL,
    message text,
    provider_turn text,
    observation_hash text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    started_at timestamp with time zone,
    finished_at timestamp with time zone,
    settings jsonb DEFAULT '{"model": null, "effort": null, "serviceTier": null}'::jsonb NOT NULL,
    activity jsonb,
    effective_settings jsonb,
    automation_kind text,
    task_change_id uuid,
    task_resumed boolean DEFAULT false NOT NULL,
    approval_revoked_at timestamp with time zone,
    task_auto_started boolean DEFAULT false NOT NULL,
    source_computer text,
    workspace_request jsonb,
    usage jsonb,
    ceiling_conversation_id uuid,
    CONSTRAINT mira_runs_state CHECK ((state = ANY (ARRAY['queued'::text, 'running'::text, 'completed'::text, 'interrupted'::text, 'failed'::text, 'needs_attention'::text])))
);

CREATE TABLE public.mira_runtime_status (
    id integer DEFAULT 1 NOT NULL,
    worker_id uuid NOT NULL,
    version text NOT NULL,
    model text,
    ready boolean NOT NULL,
    message text,
    heartbeat_at timestamp with time zone NOT NULL,
    models jsonb DEFAULT '[]'::jsonb NOT NULL,
    integrations jsonb DEFAULT '[]'::jsonb NOT NULL,
    skill_catalog_hash text,
    skill_catalog_worker_id uuid,
    deployment_drained_for uuid,
    quotas jsonb DEFAULT '[]'::jsonb NOT NULL,
    chosen_model text,
    chosen_effort text,
    providers jsonb DEFAULT '[]'::jsonb NOT NULL,
    fallback_models jsonb DEFAULT '[]'::jsonb NOT NULL,
    CONSTRAINT mira_runtime_status_fallback_models CHECK (((jsonb_typeof(fallback_models) = 'array'::text) AND (jsonb_array_length(fallback_models) <= 3))),
    CONSTRAINT mira_runtime_status_singleton CHECK ((id = 1))
);

CREATE TABLE public.mira_social_cooldowns (
    owner text NOT NULL,
    until timestamp with time zone NOT NULL
);

CREATE TABLE public.mira_social_drafts (
    id uuid NOT NULL,
    owner text NOT NULL,
    conversation_id uuid,
    agent_name text NOT NULL,
    binding_hash text NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    state text DEFAULT 'draft'::text NOT NULL,
    content jsonb NOT NULL,
    content_hash text NOT NULL,
    approved_version integer,
    approved_by text,
    approved_at timestamp with time zone,
    control_stamp text,
    attempt_token uuid,
    retry_after timestamp with time zone,
    started_at timestamp with time zone,
    provider_id text,
    verification_code text,
    challenge text,
    expires_at timestamp with time zone,
    answer text,
    message text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    approval_run_id uuid,
    CONSTRAINT mira_social_drafts_approval CHECK (((state = ANY (ARRAY['draft'::text, 'cancelled'::text])) OR ((approved_version IS NOT NULL) AND (approved_by IS NOT NULL) AND (approved_at IS NOT NULL) AND (control_stamp IS NOT NULL)))),
    CONSTRAINT mira_social_drafts_state CHECK ((state = ANY (ARRAY['draft'::text, 'queued'::text, 'publishing'::text, 'verification_required'::text, 'queued_verification'::text, 'verifying'::text, 'submitted'::text, 'needs_attention'::text, 'cancelled'::text]))),
    CONSTRAINT mira_social_drafts_verification CHECK (((state <> ALL (ARRAY['verification_required'::text, 'queued_verification'::text, 'verifying'::text])) OR ((provider_id IS NOT NULL) AND (verification_code IS NOT NULL) AND (challenge IS NOT NULL) AND (expires_at IS NOT NULL)))),
    CONSTRAINT mira_social_drafts_version CHECK ((version >= 1))
);

CREATE TABLE public.mira_switches (
    owner text NOT NULL,
    key text NOT NULL,
    enabled boolean NOT NULL,
    reason text,
    until timestamp with time zone,
    version integer DEFAULT 1 NOT NULL,
    changed_at timestamp with time zone DEFAULT now() NOT NULL,
    binding_hash text,
    binding_activated_at timestamp with time zone,
    skill_resume_at timestamp with time zone,
    CONSTRAINT mira_switches_intent CHECK (((enabled AND (reason IS NULL) AND (until IS NULL)) OR ((NOT enabled) AND ((length(reason) >= 1) AND (length(reason) <= 1000))))),
    CONSTRAINT mira_switches_skill_resume CHECK ((((key ~~ 'skill:%'::text) AND (until IS NULL) AND ((NOT enabled) OR (skill_resume_at IS NULL))) OR ((key !~~ 'skill:%'::text) AND (skill_resume_at IS NULL))))
);

CREATE TABLE public.mira_task_continuation_cursor (
    id integer DEFAULT 1 NOT NULL,
    after_id uuid NOT NULL,
    CONSTRAINT mira_task_continuation_cursor_singleton CHECK ((id = 1))
);

CREATE TABLE public.mira_tasks (
    id uuid NOT NULL,
    owner text NOT NULL,
    title text NOT NULL,
    description text NOT NULL,
    status text NOT NULL,
    assignee text NOT NULL,
    priority text NOT NULL,
    labels jsonb DEFAULT '[]'::jsonb NOT NULL,
    due_at timestamp with time zone,
    completion_criteria text NOT NULL,
    conversation_id uuid,
    version integer DEFAULT 1 NOT NULL,
    deleted_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    work_stopped_at timestamp with time zone,
    auto_start boolean DEFAULT false NOT NULL,
    auto_start_revoked_at timestamp with time zone,
    task_number integer NOT NULL,
    completed_at timestamp with time zone,
    preparation_key uuid,
    preparation_updates jsonb,
    fallback_models jsonb DEFAULT '[]'::jsonb NOT NULL,
    CONSTRAINT mira_tasks_assignee CHECK ((assignee = ANY (ARRAY['mira'::text, 'operator'::text]))),
    CONSTRAINT mira_tasks_fallback_models CHECK (((jsonb_typeof(fallback_models) = 'array'::text) AND (jsonb_array_length(fallback_models) <= 3))),
    CONSTRAINT mira_tasks_priority CHECK ((priority = ANY (ARRAY['low'::text, 'normal'::text, 'high'::text, 'urgent'::text]))),
    CONSTRAINT mira_tasks_state CHECK ((status = ANY (ARRAY['todo'::text, 'in_progress'::text, 'blocked'::text, 'done'::text])))
);

CREATE TABLE public.mira_tool_receipts (
    id uuid NOT NULL,
    run_id uuid NOT NULL,
    call_id text NOT NULL,
    tool text NOT NULL,
    input_hash text NOT NULL,
    state text NOT NULL,
    message text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    finished_at timestamp with time zone,
    proposal jsonb,
    read_only boolean DEFAULT false NOT NULL,
    file_change jsonb,
    command_record jsonb
);

CREATE TABLE public.mira_work_notes (
    id uuid NOT NULL,
    run_id uuid NOT NULL,
    content text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    event text,
    CONSTRAINT mira_work_notes_event_check CHECK (((length(event) >= 1) AND (length(event) <= 40)))
);

CREATE TABLE public.notification_receipts (
    notification_id uuid NOT NULL,
    actor text NOT NULL,
    read_at timestamp with time zone,
    dismissed_at timestamp with time zone
);

CREATE TABLE public.operation_audit (
    id uuid NOT NULL,
    actor text NOT NULL,
    action text NOT NULL,
    target text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    message text,
    CONSTRAINT operation_audit_message_length CHECK (((message IS NULL) OR ((length(message) >= 1) AND (length(message) <= 500))))
);

CREATE TABLE public.operation_rate_windows (
    key text NOT NULL,
    count integer NOT NULL,
    expires_at timestamp with time zone NOT NULL
);

CREATE TABLE public.operation_snapshots (
    key text NOT NULL,
    value jsonb NOT NULL,
    captured_at timestamp with time zone NOT NULL
);

CREATE TABLE public.operational_incidents (
    id uuid NOT NULL,
    source_key text NOT NULL,
    name text NOT NULL,
    host text,
    service text,
    severity text NOT NULL,
    state text NOT NULL,
    started_at timestamp with time zone NOT NULL,
    resolved_at timestamp with time zone,
    observed_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT operational_incidents_severity CHECK ((severity = ANY (ARRAY['info'::text, 'warning'::text, 'error'::text]))),
    CONSTRAINT operational_incidents_state CHECK ((state = ANY (ARRAY['active'::text, 'suppressed'::text, 'resolved'::text])))
);

CREATE TABLE public.release_deployment_policies (
    target text NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    configuration text NOT NULL,
    mode text DEFAULT 'manual'::text NOT NULL,
    "window" jsonb NOT NULL,
    time_zone text NOT NULL,
    paused boolean DEFAULT false NOT NULL,
    disable_reason text,
    disabled_until timestamp with time zone,
    updated_by text NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT release_deployment_policies_configuration CHECK ((configuration ~ '^[a-f0-9]{64}$'::text)),
    CONSTRAINT release_deployment_policies_mode CHECK ((mode = ANY (ARRAY['manual'::text, 'patch'::text, 'minor'::text]))),
    CONSTRAINT release_deployment_policies_pause CHECK (((paused AND (disable_reason IS NOT NULL) AND ((length(disable_reason) >= 1) AND (length(disable_reason) <= 1000))) OR ((NOT paused) AND (disable_reason IS NULL) AND (disabled_until IS NULL)))),
    CONSTRAINT release_deployment_policies_version CHECK ((version > 0))
);

CREATE TABLE public.release_deployments (
    id uuid NOT NULL,
    target text NOT NULL,
    requested_by text NOT NULL,
    request_key text NOT NULL,
    confirmation_revision text NOT NULL,
    configuration text NOT NULL,
    plan jsonb NOT NULL,
    state text NOT NULL,
    phase text NOT NULL,
    message text,
    receipt jsonb,
    controller uuid,
    lease_token uuid,
    lease_expires_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    finished_at timestamp with time zone,
    policy_version integer,
    window_ends_at timestamp with time zone,
    CONSTRAINT release_deployments_automatic CHECK ((((policy_version IS NULL) AND (window_ends_at IS NULL)) OR ((policy_version IS NOT NULL) AND (policy_version > 0) AND (window_ends_at IS NOT NULL)))),
    CONSTRAINT release_deployments_completion CHECK ((((state = ANY (ARRAY['succeeded'::text, 'cancelled'::text])) AND (finished_at IS NOT NULL)) OR ((state = ANY (ARRAY['waiting'::text, 'submitting'::text, 'running'::text, 'unknown'::text])) AND (finished_at IS NULL)) OR (state = 'failed'::text))),
    CONSTRAINT release_deployments_configuration CHECK ((configuration ~ '^[a-f0-9]{64}$'::text)),
    CONSTRAINT release_deployments_lease CHECK ((((controller IS NULL) AND (lease_token IS NULL) AND (lease_expires_at IS NULL)) OR ((controller IS NOT NULL) AND (lease_token IS NOT NULL) AND (lease_expires_at IS NOT NULL)))),
    CONSTRAINT release_deployments_message CHECK (((message IS NULL) OR ((length(message) >= 1) AND (length(message) <= 500)))),
    CONSTRAINT release_deployments_state CHECK ((state = ANY (ARRAY['waiting'::text, 'submitting'::text, 'running'::text, 'succeeded'::text, 'failed'::text, 'cancelled'::text, 'unknown'::text])))
);

CREATE TABLE public.resource_leases (
    key text NOT NULL,
    run_id uuid NOT NULL,
    lease_token uuid NOT NULL
);

CREATE TABLE public.update_policies (
    target text NOT NULL,
    enabled boolean DEFAULT false NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    configuration text NOT NULL,
    allow_digest boolean DEFAULT false NOT NULL,
    CONSTRAINT update_policies_version CHECK ((version >= 1))
);

CREATE TABLE public.worker_control (
    id integer DEFAULT 1 NOT NULL,
    paused boolean DEFAULT false NOT NULL,
    version integer DEFAULT 1 NOT NULL,
    updated_at timestamp with time zone,
    updated_by text,
    CONSTRAINT worker_control_singleton CHECK ((id = 1))
);

CREATE TABLE public.workers (
    id uuid NOT NULL,
    version text NOT NULL,
    heartbeat_at timestamp with time zone NOT NULL,
    capacity integer NOT NULL,
    draining boolean DEFAULT false NOT NULL,
    started_at timestamp with time zone DEFAULT now() NOT NULL,
    reserved_capacity integer DEFAULT 0 NOT NULL,
    deployment_protocol integer DEFAULT 0 NOT NULL,
    deployment_drained_for uuid
);

ALTER TABLE ONLY public.automation_accounts
    ADD CONSTRAINT automation_accounts_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.automation_credentials
    ADD CONSTRAINT automation_credentials_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.automation_credentials
    ADD CONSTRAINT automation_credentials_prefix_key UNIQUE (prefix);

ALTER TABLE ONLY public.automation_personal_owners
    ADD CONSTRAINT automation_personal_owners_pkey PRIMARY KEY (account_id);

ALTER TABLE ONLY public.availability_backfill
    ADD CONSTRAINT availability_backfill_pkey PRIMARY KEY (kind, resource);

ALTER TABLE ONLY public.availability_days
    ADD CONSTRAINT availability_days_pkey PRIMARY KEY (kind, resource, day);

ALTER TABLE ONLY public.dashboard_notifications
    ADD CONSTRAINT dashboard_notifications_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.homelab_domain_events
    ADD CONSTRAINT homelab_domain_events_owner_stream_position_key UNIQUE (owner, stream, "position");

ALTER TABLE ONLY public.homelab_domain_events
    ADD CONSTRAINT homelab_domain_events_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.homelab_event_heads
    ADD CONSTRAINT homelab_event_heads_pkey PRIMARY KEY (owner, stream);

ALTER TABLE ONLY public.homelab_event_webhooks
    ADD CONSTRAINT homelab_event_webhooks_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.job_run_counts
    ADD CONSTRAINT job_run_counts_pkey PRIMARY KEY (state);

ALTER TABLE ONLY public.job_runs
    ADD CONSTRAINT job_runs_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.job_schedules
    ADD CONSTRAINT job_schedules_action_key UNIQUE (action);

ALTER TABLE ONLY public.job_schedules
    ADD CONSTRAINT job_schedules_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_addressees
    ADD CONSTRAINT mira_addressees_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_agents
    ADD CONSTRAINT mira_agents_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_attachments
    ADD CONSTRAINT mira_attachments_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_audit
    ADD CONSTRAINT mira_audit_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_automations
    ADD CONSTRAINT mira_automations_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_browser_access
    ADD CONSTRAINT mira_browser_access_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_browser_commands
    ADD CONSTRAINT mira_browser_commands_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_browser_consoles
    ADD CONSTRAINT mira_browser_consoles_pkey PRIMARY KEY (access_id);

ALTER TABLE ONLY public.mira_browser_processes
    ADD CONSTRAINT mira_browser_processes_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_browser_profiles
    ADD CONSTRAINT mira_browser_profiles_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_browser_workspaces
    ADD CONSTRAINT mira_browser_workspaces_pkey PRIMARY KEY (conversation_id, host_binding);

ALTER TABLE ONLY public.mira_calendar_events
    ADD CONSTRAINT mira_calendar_events_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_channel_members
    ADD CONSTRAINT mira_channel_members_pkey PRIMARY KEY (channel_id, agent_id);

ALTER TABLE ONLY public.mira_channels
    ADD CONSTRAINT mira_channels_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_chat_inputs
    ADD CONSTRAINT mira_chat_inputs_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_chat_inputs
    ADD CONSTRAINT mira_chat_inputs_request_key_key UNIQUE (request_key);

ALTER TABLE ONLY public.mira_chatgpt_login
    ADD CONSTRAINT mira_chatgpt_login_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_code_jobs
    ADD CONSTRAINT mira_code_jobs_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_code_publications
    ADD CONSTRAINT mira_code_publications_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_computer_access
    ADD CONSTRAINT mira_computer_access_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_computer_commands
    ADD CONSTRAINT mira_computer_commands_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_computers
    ADD CONSTRAINT mira_computers_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_control_windows
    ADD CONSTRAINT mira_control_windows_pkey PRIMARY KEY (owner, key, version);

ALTER TABLE ONLY public.mira_conversations
    ADD CONSTRAINT mira_conversations_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_event_deliveries
    ADD CONSTRAINT mira_event_deliveries_pkey PRIMARY KEY (event_id, automation_id);

ALTER TABLE ONLY public.mira_events
    ADD CONSTRAINT mira_events_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_flow_runs
    ADD CONSTRAINT mira_flow_runs_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_flows
    ADD CONSTRAINT mira_flows_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_git_links
    ADD CONSTRAINT mira_git_links_owner_conversation_id_task_id_number_key UNIQUE NULLS NOT DISTINCT (owner, conversation_id, task_id, number);

ALTER TABLE ONLY public.mira_git_links
    ADD CONSTRAINT mira_git_links_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_git_reads
    ADD CONSTRAINT mira_git_reads_owner_number_page_key UNIQUE (owner, number, page);

ALTER TABLE ONLY public.mira_git_reads
    ADD CONSTRAINT mira_git_reads_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_improvement_grants
    ADD CONSTRAINT mira_improvement_grants_pkey PRIMARY KEY (automation_id);

ALTER TABLE ONLY public.mira_improvements
    ADD CONSTRAINT mira_improvements_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_improvements
    ADD CONSTRAINT mira_improvements_run_id_key UNIQUE (run_id);

ALTER TABLE ONLY public.mira_integration_receivers
    ADD CONSTRAINT mira_integration_receivers_pkey PRIMARY KEY (key);

ALTER TABLE ONLY public.mira_integration_state
    ADD CONSTRAINT mira_integration_state_pkey PRIMARY KEY (owner, key);

ALTER TABLE ONLY public.mira_mail_drafts
    ADD CONSTRAINT mira_mail_drafts_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_mail_intake
    ADD CONSTRAINT mira_mail_intake_pkey PRIMARY KEY (owner);

ALTER TABLE ONLY public.mira_memory_chunks
    ADD CONSTRAINT mira_memory_chunks_pkey PRIMARY KEY (memory_id, ordinal);

ALTER TABLE ONLY public.mira_memory
    ADD CONSTRAINT mira_memory_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_message_reactions
    ADD CONSTRAINT mira_message_reactions_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_message_replies
    ADD CONSTRAINT mira_message_replies_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_messages
    ADD CONSTRAINT mira_messages_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_notice_state
    ADD CONSTRAINT mira_notice_state_pkey PRIMARY KEY (owner, key);

ALTER TABLE ONLY public.mira_progress
    ADD CONSTRAINT mira_progress_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_publications
    ADD CONSTRAINT mira_publications_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_reports
    ADD CONSTRAINT mira_reports_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_runs
    ADD CONSTRAINT mira_runs_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_runs
    ADD CONSTRAINT mira_runs_request_key_key UNIQUE (request_key);

ALTER TABLE ONLY public.mira_runtime_status
    ADD CONSTRAINT mira_runtime_status_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_social_cooldowns
    ADD CONSTRAINT mira_social_cooldowns_pkey PRIMARY KEY (owner);

ALTER TABLE ONLY public.mira_social_drafts
    ADD CONSTRAINT mira_social_drafts_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_switches
    ADD CONSTRAINT mira_switches_pkey PRIMARY KEY (owner, key);

ALTER TABLE ONLY public.mira_task_continuation_cursor
    ADD CONSTRAINT mira_task_continuation_cursor_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_tasks
    ADD CONSTRAINT mira_tasks_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_tool_receipts
    ADD CONSTRAINT mira_tool_receipts_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.mira_work_notes
    ADD CONSTRAINT mira_work_notes_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.notification_receipts
    ADD CONSTRAINT notification_receipts_pkey PRIMARY KEY (notification_id, actor);

ALTER TABLE ONLY public.operation_audit
    ADD CONSTRAINT operation_audit_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.operation_rate_windows
    ADD CONSTRAINT operation_rate_windows_pkey PRIMARY KEY (key);

ALTER TABLE ONLY public.operation_snapshots
    ADD CONSTRAINT operation_snapshots_pkey PRIMARY KEY (key);

ALTER TABLE ONLY public.operational_incidents
    ADD CONSTRAINT operational_incidents_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.operational_incidents
    ADD CONSTRAINT operational_incidents_source_key_key UNIQUE (source_key);

ALTER TABLE ONLY public.release_deployment_policies
    ADD CONSTRAINT release_deployment_policies_pkey PRIMARY KEY (target);

ALTER TABLE ONLY public.release_deployments
    ADD CONSTRAINT release_deployments_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.release_deployments
    ADD CONSTRAINT release_deployments_request_key_key UNIQUE (request_key);

ALTER TABLE ONLY public.resource_leases
    ADD CONSTRAINT resource_leases_pkey PRIMARY KEY (key);

ALTER TABLE ONLY public.update_policies
    ADD CONSTRAINT update_policies_pkey PRIMARY KEY (target);

ALTER TABLE ONLY public.worker_control
    ADD CONSTRAINT worker_control_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.workers
    ADD CONSTRAINT workers_pkey PRIMARY KEY (id);

CREATE UNIQUE INDEX dashboard_notifications_publication_order ON public.dashboard_notifications USING btree (publication_order);

CREATE INDEX dashboard_notifications_severity_id ON public.dashboard_notifications USING btree (severity, id);

CREATE UNIQUE INDEX dashboard_notifications_source_key ON public.dashboard_notifications USING btree (source, source_key);

CREATE INDEX homelab_domain_events_owner_time ON public.homelab_domain_events USING btree (owner, occurred_at, id);

CREATE INDEX homelab_domain_events_retention ON public.homelab_domain_events USING btree (occurred_at, id);

CREATE INDEX homelab_event_webhook_due ON public.homelab_event_webhooks USING btree (next_attempt);

CREATE INDEX job_runs_action_history ON public.job_runs USING btree (action, id);

CREATE INDEX job_runs_finished ON public.job_runs USING btree (finished_at) WHERE (state = ANY (ARRAY['succeeded'::text, 'failed'::text, 'timed_out'::text, 'cancelled'::text]));

CREATE UNIQUE INDEX job_runs_idempotency ON public.job_runs USING btree (idempotency_key);

CREATE INDEX job_runs_queue ON public.job_runs USING btree (state, available_at, priority);

CREATE INDEX job_runs_sort_actor ON public.job_runs USING btree (lower(
CASE
    WHEN starts_with(requested_by, 'human:'::text) THEN ('User: '::text || SUBSTRING(requested_by FROM 7))
    ELSE requested_by
END), id);

CREATE INDEX job_runs_sort_attempt ON public.job_runs USING btree (attempt, id);

CREATE INDEX job_runs_sort_created ON public.job_runs USING btree (created_at, id);

CREATE INDEX job_runs_sort_label ON public.job_runs USING btree (lower(label), id);

CREATE INDEX job_runs_sort_size ON public.job_runs USING btree (resource_class, id);

CREATE INDEX job_runs_sort_state ON public.job_runs USING btree (state, id);

CREATE INDEX mira_addressees_pending ON public.mira_addressees USING btree (conversation_id, message_id, "position") WHERE (state = 'pending'::text);

CREATE UNIQUE INDEX mira_agents_name ON public.mira_agents USING btree (owner, lower(name));

CREATE INDEX mira_attachments_owner ON public.mira_attachments USING btree (owner, id);

CREATE INDEX mira_audit_owner ON public.mira_audit USING btree (owner, id);

CREATE INDEX mira_audit_task_changes_latest ON public.mira_audit USING btree (owner, target, created_at DESC NULLS LAST, id DESC NULLS LAST) WHERE ((actor = ('human:'::text || owner)) AND (action = ANY (ARRAY['task.created'::text, 'task.updated'::text, 'task.progress_added'::text, 'task.progress_edited'::text, 'task.progress_deleted'::text])));

CREATE INDEX mira_audit_task_changes_recent ON public.mira_audit USING btree (created_at) WHERE ((actor = ('human:'::text || owner)) AND (action = ANY (ARRAY['task.created'::text, 'task.updated'::text, 'task.progress_added'::text, 'task.progress_edited'::text, 'task.progress_deleted'::text])));

CREATE INDEX mira_audit_task_other_authors ON public.mira_audit USING btree (owner, target) WHERE ((actor <> ('human:'::text || owner)) AND (action = ANY (ARRAY['task.created'::text, 'task.updated'::text])));

CREATE INDEX mira_audit_task_work_latest ON public.mira_audit USING btree (owner, target, id DESC NULLS LAST) WHERE ((actor = ('human:'::text || owner)) AND (action = ANY (ARRAY['task.created'::text, 'task.updated'::text, 'task.progress_added'::text, 'task.progress_edited'::text, 'task.progress_deleted'::text])));

CREATE INDEX mira_audit_task_work_recent ON public.mira_audit USING btree (created_at) WHERE ((actor = ('human:'::text || owner)) AND (action = ANY (ARRAY['task.auto_start_requested'::text, 'task.resume_requested'::text, 'task.updated'::text, 'task.progress_added'::text, 'task.progress_edited'::text, 'task.progress_deleted'::text])));

CREATE INDEX mira_audit_task_work_started ON public.mira_audit USING btree (owner, target) WHERE (((actor = ('human:'::text || owner)) AND (action = 'task.run_requested'::text)) OR ((actor = 'mira:scheduler'::text) AND (action = 'task.auto_started'::text)));

CREATE INDEX mira_automations_due ON public.mira_automations USING btree (next_run_at);

CREATE UNIQUE INDEX mira_browser_access_conversation ON public.mira_browser_access USING btree (owner, conversation_id) WHERE (state <> 'closed'::text);

CREATE INDEX mira_browser_access_history ON public.mira_browser_access USING btree (owner, created_at, id);

CREATE UNIQUE INDEX mira_browser_commands_active ON public.mira_browser_commands USING btree (access_id) WHERE (state = ANY (ARRAY['queued'::text, 'claimed'::text, 'completed'::text]));

CREATE INDEX mira_browser_commands_cleanup ON public.mira_browser_commands USING btree (state, expires_at);

CREATE INDEX mira_browser_commands_owner ON public.mira_browser_commands USING btree (owner, state);

CREATE UNIQUE INDEX mira_browser_process_access ON public.mira_browser_processes USING btree (access_id);

CREATE UNIQUE INDEX mira_browser_process_container ON public.mira_browser_processes USING btree (host_id, container_id);

CREATE UNIQUE INDEX mira_browser_process_network ON public.mira_browser_processes USING btree (host_id, network_id) WHERE (state <> 'removed'::text);

CREATE INDEX mira_browser_process_recovery ON public.mira_browser_processes USING btree (host_id, state, lease_expires_at);

CREATE INDEX mira_browser_profiles_owner ON public.mira_browser_profiles USING btree (owner, state);

CREATE UNIQUE INDEX mira_browser_profiles_quota_slot ON public.mira_browser_profiles USING btree (quota_slot);

CREATE INDEX mira_calendar_mira_due ON public.mira_calendar_events USING btree (mira_reminder_at, id) WHERE ((mira_reminder_at IS NOT NULL) AND (mira_reminder_run_id IS NULL));

CREATE INDEX mira_calendar_operator_due ON public.mira_calendar_events USING btree (operator_reminder_at, id) WHERE ((operator_reminder_at IS NOT NULL) AND (operator_reminded_at IS NULL));

CREATE INDEX mira_calendar_owner_start ON public.mira_calendar_events USING btree (owner, starts_at, id);

CREATE UNIQUE INDEX mira_calendar_reminder_run ON public.mira_calendar_events USING btree (mira_reminder_run_id) WHERE (mira_reminder_run_id IS NOT NULL);

CREATE INDEX mira_channel_members_agent ON public.mira_channel_members USING btree (agent_id);

CREATE UNIQUE INDEX mira_channels_name ON public.mira_channels USING btree (owner, lower(name));

CREATE INDEX mira_chat_inputs_conversation ON public.mira_chat_inputs USING btree (conversation_id, id);

CREATE INDEX mira_chat_inputs_pending ON public.mira_chat_inputs USING btree (state, id);

CREATE UNIQUE INDEX mira_code_check_once ON public.mira_code_publications USING btree (check_id) WHERE (state <> ALL (ARRAY['draft'::text, 'cancelled'::text]));

CREATE INDEX mira_code_jobs_dispatch ON public.mira_code_jobs USING btree (cleanup, state, retry_at);

CREATE INDEX mira_code_jobs_owner ON public.mira_code_jobs USING btree (owner, created_at, id);

CREATE UNIQUE INDEX mira_code_jobs_single_active ON public.mira_code_jobs USING btree ((true)) WHERE (cleanup = 'pending'::text);

CREATE UNIQUE INDEX mira_code_one_active ON public.mira_code_publications USING btree ((true)) WHERE (state = 'publishing'::text);

CREATE INDEX mira_code_owner ON public.mira_code_publications USING btree (owner, created_at, id);

CREATE INDEX mira_code_queue ON public.mira_code_publications USING btree (state, id);

CREATE UNIQUE INDEX mira_computer_access_computer ON public.mira_computer_access USING btree (computer_id) WHERE (state = ANY (ARRAY['pending'::text, 'active'::text]));

CREATE INDEX mira_computer_access_owner ON public.mira_computer_access USING btree (owner, created_at, id);

CREATE UNIQUE INDEX mira_computer_access_run ON public.mira_computer_access USING btree (run_id) WHERE (state = ANY (ARRAY['pending'::text, 'active'::text]));

CREATE INDEX mira_computer_commands_access ON public.mira_computer_commands USING btree (access_id);

CREATE UNIQUE INDEX mira_computer_commands_active ON public.mira_computer_commands USING btree (access_id) WHERE (state = ANY (ARRAY['queued'::text, 'claimed'::text, 'completed'::text]));

CREATE INDEX mira_computer_commands_cleanup ON public.mira_computer_commands USING btree (state, expires_at);

CREATE INDEX mira_computer_commands_owner ON public.mira_computer_commands USING btree (owner, state);

CREATE INDEX mira_computers_owner ON public.mira_computers USING btree (owner, created_at, id);

CREATE INDEX mira_control_windows_eligibility ON public.mira_control_windows USING btree (owner, key, started_at);

CREATE INDEX mira_conversations_activity ON public.mira_conversations USING btree (owner, updated_at, id) WHERE (deleted_at IS NULL);

CREATE INDEX mira_conversations_channel ON public.mira_conversations USING btree (channel_id) WHERE (channel_id IS NOT NULL);

CREATE INDEX mira_conversations_owner ON public.mira_conversations USING btree (owner, id);

CREATE INDEX mira_conversations_parent_run ON public.mira_conversations USING btree (parent_run_id) WHERE (parent_run_id IS NOT NULL);

CREATE INDEX mira_conversations_unreported ON public.mira_conversations USING btree (parent_run_id) WHERE ((parent_run_id IS NOT NULL) AND (reported_at IS NULL));

CREATE INDEX mira_events_pending ON public.mira_event_deliveries USING btree (state, next_attempt_at);

CREATE INDEX mira_events_received_cleanup ON public.mira_events USING btree (kind, received_at);

CREATE INDEX mira_events_received_owner ON public.mira_events USING btree (owner, kind, received_at);

CREATE INDEX mira_events_run ON public.mira_event_deliveries USING btree (run_id);

CREATE UNIQUE INDEX mira_events_source ON public.mira_events USING btree (owner, kind, source_key);

CREATE INDEX mira_flow_runs_parent ON public.mira_flow_runs USING btree (parent_run_id);

CREATE UNIQUE INDEX mira_flows_name ON public.mira_flows USING btree (owner, lower(name));

CREATE UNIQUE INDEX mira_improvements_one_active ON public.mira_improvements USING btree ((true)) WHERE (state = ANY (ARRAY['queued'::text, 'checking'::text, 'publishing'::text]));

CREATE INDEX mira_improvements_owner ON public.mira_improvements USING btree (owner, id);

CREATE INDEX mira_improvements_queue ON public.mira_improvements USING btree (state, id);

CREATE INDEX mira_mail_drafts_dispatch ON public.mira_mail_drafts USING btree (state, id);

CREATE INDEX mira_mail_drafts_owner ON public.mira_mail_drafts USING btree (owner, created_at, id);

CREATE INDEX mira_memory_chunks_embedding ON public.mira_memory_chunks USING hnsw (embedding vectors.halfvec_cosine_ops);

CREATE INDEX mira_memory_chunks_pending ON public.mira_memory_chunks USING btree (memory_id) WHERE (embedding IS NULL);

CREATE INDEX mira_memory_chunks_words ON public.mira_memory_chunks USING gin (words);

CREATE INDEX mira_memory_deleted ON public.mira_memory USING btree (deleted_at) WHERE (deleted_at IS NOT NULL);

CREATE INDEX mira_memory_owner ON public.mira_memory USING btree (owner, id);

CREATE INDEX mira_message_reactions_agent ON public.mira_message_reactions USING btree (agent_id) WHERE (agent_id IS NOT NULL);

CREATE INDEX mira_message_reactions_conversation ON public.mira_message_reactions USING btree (conversation_id, created_at);

CREATE UNIQUE INDEX mira_message_reactions_once ON public.mira_message_reactions USING btree (message_id, reply_id, reactor, agent_id, emoji) NULLS NOT DISTINCT;

CREATE INDEX mira_message_replies_conversation ON public.mira_message_replies USING btree (conversation_id, id);

CREATE INDEX mira_message_replies_message ON public.mira_message_replies USING btree (message_id);

CREATE INDEX mira_messages_conversation ON public.mira_messages USING btree (conversation_id, id);

CREATE INDEX mira_messages_search ON public.mira_messages USING gin (to_tsvector('simple'::regconfig, content)) WHERE (state = 'completed'::text);

CREATE UNIQUE INDEX mira_progress_revision ON public.mira_progress USING btree (revision) WHERE (revision IS NOT NULL);

CREATE INDEX mira_progress_task ON public.mira_progress USING btree (task_id, id);

CREATE UNIQUE INDEX mira_publications_active_owner ON public.mira_publications USING btree (owner) WHERE (state = 'publishing'::text);

CREATE INDEX mira_publications_dispatch ON public.mira_publications USING btree (state, id);

CREATE INDEX mira_publications_owner ON public.mira_publications USING btree (owner, created_at, id);

CREATE INDEX mira_reports_owner ON public.mira_reports USING btree (owner, id);

CREATE INDEX mira_runs_conversation ON public.mira_runs USING btree (conversation_id, manual);

CREATE INDEX mira_runs_conversation_history ON public.mira_runs USING btree (conversation_id, id);

CREATE INDEX mira_runs_conversation_task ON public.mira_runs USING btree (owner, conversation_id, task_id) WHERE (task_id IS NOT NULL);

CREATE UNIQUE INDEX mira_runs_one_active_conversation ON public.mira_runs USING btree (conversation_id) WHERE (state = ANY (ARRAY['queued'::text, 'running'::text]));

CREATE UNIQUE INDEX mira_runs_one_active_task ON public.mira_runs USING btree (task_id) WHERE ((task_id IS NOT NULL) AND (state = ANY (ARRAY['queued'::text, 'running'::text])));

CREATE INDEX mira_runs_owner ON public.mira_runs USING btree (owner, id);

CREATE INDEX mira_runs_owner_created ON public.mira_runs USING btree (owner, created_at, id);

CREATE INDEX mira_runs_owner_state ON public.mira_runs USING btree (owner, state, id);

CREATE INDEX mira_runs_queue ON public.mira_runs USING btree (state, priority, id);

CREATE INDEX mira_runs_task ON public.mira_runs USING btree (owner, task_id, id);

CREATE UNIQUE INDEX mira_social_drafts_active_owner ON public.mira_social_drafts USING btree (owner) WHERE (state = ANY (ARRAY['publishing'::text, 'verifying'::text]));

CREATE INDEX mira_social_drafts_dispatch ON public.mira_social_drafts USING btree (state, id);

CREATE INDEX mira_social_drafts_owner ON public.mira_social_drafts USING btree (owner, created_at, id);

CREATE UNIQUE INDEX mira_tasks_active_preparation ON public.mira_tasks USING btree (owner, preparation_key) WHERE ((preparation_key IS NOT NULL) AND (deleted_at IS NULL));

CREATE INDEX mira_tasks_conversation ON public.mira_tasks USING btree (owner, conversation_id, id) WHERE (deleted_at IS NULL);

CREATE INDEX mira_tasks_due ON public.mira_tasks USING btree (due_at, id) WHERE ((deleted_at IS NULL) AND (status <> 'done'::text) AND (due_at IS NOT NULL));

CREATE INDEX mira_tasks_owner ON public.mira_tasks USING btree (owner, id);

CREATE UNIQUE INDEX mira_tasks_owner_number ON public.mira_tasks USING btree (owner, task_number);

CREATE UNIQUE INDEX mira_tool_receipts_call ON public.mira_tool_receipts USING btree (run_id, call_id);

CREATE INDEX mira_tool_receipts_proposals ON public.mira_tool_receipts USING btree (state, created_at) WHERE (proposal IS NOT NULL);

CREATE INDEX mira_work_file_expiry ON public.mira_attachments USING btree (created_at, id) WHERE (((work_run_id IS NOT NULL) OR (work_job_id IS NOT NULL)) AND (deleted_at IS NULL));

CREATE INDEX mira_work_notes_run ON public.mira_work_notes USING btree (run_id, created_at, id);

CREATE INDEX notification_receipts_actor ON public.notification_receipts USING btree (actor, notification_id);

CREATE INDEX operation_audit_created ON public.operation_audit USING btree (created_at);

CREATE INDEX operation_audit_target ON public.operation_audit USING btree (target, id);

CREATE INDEX operational_incidents_resolution ON public.operational_incidents USING btree (state, resolved_at DESC, id DESC);

CREATE INDEX operational_incidents_state_id ON public.operational_incidents USING btree (state, id);

CREATE UNIQUE INDEX release_deployments_active ON public.release_deployments USING btree ((true)) WHERE (finished_at IS NULL);

CREATE INDEX release_deployments_auth_observations ON public.release_deployments USING btree (target, configuration, id DESC) WHERE (((receipt -> 'auth'::text) ->> 'state'::text) = 'succeeded'::text);

CREATE INDEX release_deployments_history ON public.release_deployments USING btree (id DESC NULLS LAST);

CREATE TRIGGER job_run_counts_delete AFTER DELETE ON public.job_runs REFERENCING OLD TABLE AS removed FOR EACH STATEMENT EXECUTE FUNCTION public.count_job_runs();

CREATE TRIGGER job_run_counts_insert AFTER INSERT ON public.job_runs REFERENCING NEW TABLE AS added FOR EACH STATEMENT EXECUTE FUNCTION public.count_job_runs();

CREATE TRIGGER job_run_counts_truncate AFTER TRUNCATE ON public.job_runs FOR EACH STATEMENT EXECUTE FUNCTION public.count_job_runs();

CREATE TRIGGER job_run_counts_update AFTER UPDATE ON public.job_runs REFERENCING OLD TABLE AS removed NEW TABLE AS added FOR EACH STATEMENT EXECUTE FUNCTION public.count_job_runs();

CREATE TRIGGER keep_mira_message_files AFTER INSERT OR UPDATE OF attachment_ids ON public.mira_messages FOR EACH ROW WHEN ((jsonb_array_length(new.attachment_ids) > 0)) EXECUTE FUNCTION public.keep_mira_message_files();

CREATE TRIGGER mira_message_reply_boundaries AFTER INSERT OR UPDATE OF parts, role, conversation_id, created_at ON public.mira_messages FOR EACH ROW EXECUTE FUNCTION public.refresh_mira_message_replies();

CREATE TRIGGER mira_reply_files BEFORE INSERT OR UPDATE OF attachment_ids, parts ON public.mira_messages FOR EACH ROW EXECUTE FUNCTION public.link_mira_reply_files();

CREATE TRIGGER mira_task_board_fields BEFORE INSERT OR UPDATE OF status ON public.mira_tasks FOR EACH ROW EXECUTE FUNCTION public.mira_task_board_fields();

CREATE TRIGGER mira_work_note_changed AFTER UPDATE OF activity ON public.mira_runs FOR EACH ROW EXECUTE FUNCTION public.record_mira_work_note();

ALTER TABLE ONLY public.automation_credentials
    ADD CONSTRAINT automation_credentials_account_id_automation_accounts_id_fkey FOREIGN KEY (account_id) REFERENCES public.automation_accounts(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.automation_personal_owners
    ADD CONSTRAINT automation_personal_owners_account_id_fkey FOREIGN KEY (account_id) REFERENCES public.automation_accounts(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.homelab_event_webhooks
    ADD CONSTRAINT homelab_event_webhooks_account_id_fkey FOREIGN KEY (account_id) REFERENCES public.automation_accounts(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.homelab_event_webhooks
    ADD CONSTRAINT homelab_event_webhooks_credential_id_fkey FOREIGN KEY (credential_id) REFERENCES public.automation_credentials(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.mira_addressees
    ADD CONSTRAINT mira_addressees_conversation_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.mira_conversations(id);

ALTER TABLE ONLY public.mira_addressees
    ADD CONSTRAINT mira_addressees_message_id_fkey FOREIGN KEY (message_id) REFERENCES public.mira_messages(id);

ALTER TABLE ONLY public.mira_agents
    ADD CONSTRAINT mira_agents_flow_id_fkey FOREIGN KEY (flow_id) REFERENCES public.mira_flows(id);

ALTER TABLE ONLY public.mira_browser_access
    ADD CONSTRAINT mira_browser_access_conversation_id_mira_conversations_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.mira_conversations(id);

ALTER TABLE ONLY public.mira_browser_access
    ADD CONSTRAINT mira_browser_access_profile_id_mira_browser_profiles_id_fkey FOREIGN KEY (profile_id) REFERENCES public.mira_browser_profiles(id);

ALTER TABLE ONLY public.mira_browser_access
    ADD CONSTRAINT mira_browser_access_run_id_mira_runs_id_fkey FOREIGN KEY (run_id) REFERENCES public.mira_runs(id);

ALTER TABLE ONLY public.mira_browser_commands
    ADD CONSTRAINT mira_browser_commands_access_id_mira_browser_access_id_fkey FOREIGN KEY (access_id) REFERENCES public.mira_browser_access(id);

ALTER TABLE ONLY public.mira_browser_commands
    ADD CONSTRAINT mira_browser_commands_id_mira_tool_receipts_id_fkey FOREIGN KEY (id) REFERENCES public.mira_tool_receipts(id);

ALTER TABLE ONLY public.mira_browser_commands
    ADD CONSTRAINT mira_browser_commands_process_id_mira_browser_processes_id_fkey FOREIGN KEY (process_id) REFERENCES public.mira_browser_processes(id);

ALTER TABLE ONLY public.mira_browser_commands
    ADD CONSTRAINT mira_browser_commands_run_id_mira_runs_id_fkey FOREIGN KEY (run_id) REFERENCES public.mira_runs(id);

ALTER TABLE ONLY public.mira_browser_consoles
    ADD CONSTRAINT mira_browser_consoles_access_id_mira_browser_access_id_fkey FOREIGN KEY (access_id) REFERENCES public.mira_browser_access(id);

ALTER TABLE ONLY public.mira_browser_processes
    ADD CONSTRAINT mira_browser_processes_access_id_mira_browser_access_id_fkey FOREIGN KEY (access_id) REFERENCES public.mira_browser_access(id);

ALTER TABLE ONLY public.mira_browser_workspaces
    ADD CONSTRAINT "mira_browser_workspaces_qmtXTrhdV0d0_fkey" FOREIGN KEY (conversation_id) REFERENCES public.mira_conversations(id);

ALTER TABLE ONLY public.mira_channel_members
    ADD CONSTRAINT mira_channel_members_agent_id_fkey FOREIGN KEY (agent_id) REFERENCES public.mira_agents(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.mira_channel_members
    ADD CONSTRAINT mira_channel_members_channel_id_fkey FOREIGN KEY (channel_id) REFERENCES public.mira_channels(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.mira_channels
    ADD CONSTRAINT mira_channels_leader_fkey FOREIGN KEY (leader) REFERENCES public.mira_agents(id) ON DELETE SET NULL;

ALTER TABLE ONLY public.mira_chat_inputs
    ADD CONSTRAINT mira_chat_inputs_conversation_id_mira_conversations_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.mira_conversations(id);

ALTER TABLE ONLY public.mira_chat_inputs
    ADD CONSTRAINT mira_chat_inputs_id_mira_messages_id_fkey FOREIGN KEY (id) REFERENCES public.mira_messages(id);

ALTER TABLE ONLY public.mira_chat_inputs
    ADD CONSTRAINT mira_chat_inputs_run_id_mira_runs_id_fkey FOREIGN KEY (run_id) REFERENCES public.mira_runs(id);

ALTER TABLE ONLY public.mira_code_jobs
    ADD CONSTRAINT mira_code_jobs_approval_run_id_mira_runs_id_fkey FOREIGN KEY (approval_run_id) REFERENCES public.mira_runs(id);

ALTER TABLE ONLY public.mira_code_jobs
    ADD CONSTRAINT mira_code_jobs_conversation_id_mira_conversations_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.mira_conversations(id);

ALTER TABLE ONLY public.mira_code_jobs
    ADD CONSTRAINT mira_code_jobs_source_receipt_id_mira_tool_receipts_id_fkey FOREIGN KEY (source_receipt_id) REFERENCES public.mira_tool_receipts(id) ON DELETE SET NULL;

ALTER TABLE ONLY public.mira_code_jobs
    ADD CONSTRAINT mira_code_jobs_task_id_mira_tasks_id_fkey FOREIGN KEY (task_id) REFERENCES public.mira_tasks(id);

ALTER TABLE ONLY public.mira_code_publications
    ADD CONSTRAINT mira_code_publications_approval_run_id_mira_runs_id_fkey FOREIGN KEY (approval_run_id) REFERENCES public.mira_runs(id);

ALTER TABLE ONLY public.mira_code_publications
    ADD CONSTRAINT mira_code_publications_check_id_mira_code_jobs_id_fkey FOREIGN KEY (check_id) REFERENCES public.mira_code_jobs(id);

ALTER TABLE ONLY public.mira_code_publications
    ADD CONSTRAINT "mira_code_publications_rYj2ZKQMF2dK_fkey" FOREIGN KEY (conversation_id) REFERENCES public.mira_conversations(id);

ALTER TABLE ONLY public.mira_computer_access
    ADD CONSTRAINT mira_computer_access_computer_id_mira_computers_id_fkey FOREIGN KEY (computer_id) REFERENCES public.mira_computers(id);

ALTER TABLE ONLY public.mira_computer_access
    ADD CONSTRAINT mira_computer_access_run_id_mira_runs_id_fkey FOREIGN KEY (run_id) REFERENCES public.mira_runs(id);

ALTER TABLE ONLY public.mira_computer_commands
    ADD CONSTRAINT mira_computer_commands_access_id_mira_computer_access_id_fkey FOREIGN KEY (access_id) REFERENCES public.mira_computer_access(id);

ALTER TABLE ONLY public.mira_computer_commands
    ADD CONSTRAINT mira_computer_commands_id_mira_tool_receipts_id_fkey FOREIGN KEY (id) REFERENCES public.mira_tool_receipts(id);

ALTER TABLE ONLY public.mira_computer_commands
    ADD CONSTRAINT mira_computer_commands_run_id_mira_runs_id_fkey FOREIGN KEY (run_id) REFERENCES public.mira_runs(id);

ALTER TABLE ONLY public.mira_conversations
    ADD CONSTRAINT mira_conversations_channel_id_fkey FOREIGN KEY (channel_id) REFERENCES public.mira_channels(id) ON DELETE SET NULL;

ALTER TABLE ONLY public.mira_event_deliveries
    ADD CONSTRAINT mira_event_deliveries_automation_id_mira_automations_id_fkey FOREIGN KEY (automation_id) REFERENCES public.mira_automations(id);

ALTER TABLE ONLY public.mira_event_deliveries
    ADD CONSTRAINT mira_event_deliveries_event_id_mira_events_id_fkey FOREIGN KEY (event_id) REFERENCES public.mira_events(id);

ALTER TABLE ONLY public.mira_event_deliveries
    ADD CONSTRAINT mira_event_deliveries_run_id_mira_runs_id_fkey FOREIGN KEY (run_id) REFERENCES public.mira_runs(id);

ALTER TABLE ONLY public.mira_events
    ADD CONSTRAINT mira_events_task_id_mira_tasks_id_fkey FOREIGN KEY (task_id) REFERENCES public.mira_tasks(id);

ALTER TABLE ONLY public.mira_flow_runs
    ADD CONSTRAINT mira_flow_runs_id_fkey FOREIGN KEY (id) REFERENCES public.mira_conversations(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.mira_flow_runs
    ADD CONSTRAINT mira_flow_runs_parent_run_id_fkey FOREIGN KEY (parent_run_id) REFERENCES public.mira_runs(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.mira_git_links
    ADD CONSTRAINT mira_git_links_conversation_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.mira_conversations(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.mira_git_links
    ADD CONSTRAINT mira_git_links_task_id_fkey FOREIGN KEY (task_id) REFERENCES public.mira_tasks(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.mira_improvement_grants
    ADD CONSTRAINT mira_improvement_grants_automation_id_mira_automations_id_fkey FOREIGN KEY (automation_id) REFERENCES public.mira_automations(id);

ALTER TABLE ONLY public.mira_improvements
    ADD CONSTRAINT mira_improvements_automation_id_mira_automations_id_fkey FOREIGN KEY (automation_id) REFERENCES public.mira_automations(id);

ALTER TABLE ONLY public.mira_improvements
    ADD CONSTRAINT mira_improvements_conversation_id_mira_conversations_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.mira_conversations(id);

ALTER TABLE ONLY public.mira_improvements
    ADD CONSTRAINT mira_improvements_run_id_mira_runs_id_fkey FOREIGN KEY (run_id) REFERENCES public.mira_runs(id);

ALTER TABLE ONLY public.mira_mail_drafts
    ADD CONSTRAINT mira_mail_drafts_approval_run_id_mira_runs_id_fkey FOREIGN KEY (approval_run_id) REFERENCES public.mira_runs(id);

ALTER TABLE ONLY public.mira_mail_drafts
    ADD CONSTRAINT mira_mail_drafts_conversation_id_mira_conversations_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.mira_conversations(id);

ALTER TABLE ONLY public.mira_memory_chunks
    ADD CONSTRAINT mira_memory_chunks_memory_id_fkey FOREIGN KEY (memory_id) REFERENCES public.mira_memory(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.mira_message_reactions
    ADD CONSTRAINT mira_message_reactions_agent_id_fkey FOREIGN KEY (agent_id) REFERENCES public.mira_agents(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.mira_message_reactions
    ADD CONSTRAINT mira_message_reactions_conversation_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.mira_conversations(id);

ALTER TABLE ONLY public.mira_message_reactions
    ADD CONSTRAINT mira_message_reactions_message_id_fkey FOREIGN KEY (message_id) REFERENCES public.mira_messages(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.mira_message_replies
    ADD CONSTRAINT mira_message_replies_conversation_id_mira_conversations_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.mira_conversations(id);

ALTER TABLE ONLY public.mira_message_replies
    ADD CONSTRAINT mira_message_replies_message_id_mira_messages_id_fkey FOREIGN KEY (message_id) REFERENCES public.mira_messages(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.mira_messages
    ADD CONSTRAINT mira_messages_conversation_id_mira_conversations_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.mira_conversations(id);

ALTER TABLE ONLY public.mira_progress
    ADD CONSTRAINT mira_progress_task_id_mira_tasks_id_fkey FOREIGN KEY (task_id) REFERENCES public.mira_tasks(id);

ALTER TABLE ONLY public.mira_publications
    ADD CONSTRAINT mira_publications_approval_run_id_mira_runs_id_fkey FOREIGN KEY (approval_run_id) REFERENCES public.mira_runs(id);

ALTER TABLE ONLY public.mira_publications
    ADD CONSTRAINT mira_publications_conversation_id_mira_conversations_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.mira_conversations(id);

ALTER TABLE ONLY public.mira_reports
    ADD CONSTRAINT mira_reports_run_id_mira_runs_id_fkey FOREIGN KEY (run_id) REFERENCES public.mira_runs(id);

ALTER TABLE ONLY public.mira_reports
    ADD CONSTRAINT mira_reports_task_id_mira_tasks_id_fkey FOREIGN KEY (task_id) REFERENCES public.mira_tasks(id);

ALTER TABLE ONLY public.mira_runs
    ADD CONSTRAINT mira_runs_assistant_message_id_mira_messages_id_fkey FOREIGN KEY (assistant_message_id) REFERENCES public.mira_messages(id);

ALTER TABLE ONLY public.mira_runs
    ADD CONSTRAINT mira_runs_automation_id_mira_automations_id_fkey FOREIGN KEY (automation_id) REFERENCES public.mira_automations(id);

ALTER TABLE ONLY public.mira_runs
    ADD CONSTRAINT mira_runs_conversation_id_mira_conversations_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.mira_conversations(id);

ALTER TABLE ONLY public.mira_runs
    ADD CONSTRAINT mira_runs_task_id_mira_tasks_id_fkey FOREIGN KEY (task_id) REFERENCES public.mira_tasks(id);

ALTER TABLE ONLY public.mira_runs
    ADD CONSTRAINT mira_runs_user_message_id_mira_messages_id_fkey FOREIGN KEY (user_message_id) REFERENCES public.mira_messages(id);

ALTER TABLE ONLY public.mira_social_drafts
    ADD CONSTRAINT mira_social_drafts_approval_run_id_mira_runs_id_fkey FOREIGN KEY (approval_run_id) REFERENCES public.mira_runs(id);

ALTER TABLE ONLY public.mira_social_drafts
    ADD CONSTRAINT mira_social_drafts_conversation_id_mira_conversations_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.mira_conversations(id);

ALTER TABLE ONLY public.mira_tasks
    ADD CONSTRAINT mira_tasks_conversation_id_mira_conversations_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.mira_conversations(id);

ALTER TABLE ONLY public.mira_tool_receipts
    ADD CONSTRAINT mira_tool_receipts_run_id_mira_runs_id_fkey FOREIGN KEY (run_id) REFERENCES public.mira_runs(id);

ALTER TABLE ONLY public.mira_work_notes
    ADD CONSTRAINT mira_work_notes_run_id_mira_runs_id_fkey FOREIGN KEY (run_id) REFERENCES public.mira_runs(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.notification_receipts
    ADD CONSTRAINT "notification_receipts_oGiQHPWc6eZn_fkey" FOREIGN KEY (notification_id) REFERENCES public.dashboard_notifications(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.resource_leases
    ADD CONSTRAINT resource_leases_run_id_job_runs_id_fkey FOREIGN KEY (run_id) REFERENCES public.job_runs(id) ON DELETE CASCADE;
