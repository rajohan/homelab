-- An ordinary memory keeps knowledge NULL and its existing ID and passages.
-- Origin binds imports to this owner. Upstream tracks the last reconciled Git text.
ALTER TABLE public.mira_memory
    ADD COLUMN knowledge jsonb,
    ADD COLUMN origin text,
    ADD COLUMN upstream text,
    ADD COLUMN editor text DEFAULT 'operator' NOT NULL,
    ADD CONSTRAINT mira_memory_page CHECK (
        (knowledge IS NULL AND origin IS NULL AND upstream IS NULL)
        OR (knowledge IS NOT NULL AND jsonb_typeof(knowledge) = 'object' AND NOT general)
    );

CREATE UNIQUE INDEX mira_memory_origin ON public.mira_memory (owner, origin) WHERE origin IS NOT NULL;

-- The parent owns access, trash expiry and deletion. Revisions are never embedded.
CREATE TABLE public.mira_memory_versions (
    memory_id uuid NOT NULL REFERENCES public.mira_memory(id) ON DELETE CASCADE,
    version integer NOT NULL,
    title text NOT NULL,
    content text NOT NULL,
    general boolean NOT NULL,
    knowledge jsonb,
    editor text NOT NULL,
    updated_at timestamp with time zone NOT NULL,
    source_run uuid,
    PRIMARY KEY (memory_id, version)
);
