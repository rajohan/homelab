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
