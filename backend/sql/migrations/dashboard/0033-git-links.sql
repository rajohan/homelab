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
-- Pages expire, are size-bounded and carry the integration's consent version.
CREATE UNLOGGED TABLE public.mira_git_reads (
    id uuid PRIMARY KEY,
    owner text NOT NULL,
    binding_hash text NOT NULL,
    control_version integer NOT NULL,
    number integer NOT NULL CHECK (number > 0),
    page integer NOT NULL CHECK (page BETWEEN 1 AND 100),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    started_at timestamptz,
    finished_at timestamptz,
    result jsonb,
    CHECK (result IS NULL OR octet_length(result::text) <= 1048576),
    UNIQUE (owner, number, page)
);
