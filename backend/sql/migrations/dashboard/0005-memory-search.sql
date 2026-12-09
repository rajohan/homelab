-- Saved memories are searched by meaning as well as by word. Each memory is split into
-- passages that carry their own word index and embedding. The vector type comes from the
-- pgvector extension, which a superuser installs in the vectors schema before this runs.
-- A deleted memory stays for a while so the operator can restore it.
SET LOCAL lock_timeout = '15s';

ALTER TABLE mira_memory
    ADD COLUMN deleted_at timestamp with time zone,
    ADD COLUMN source_run uuid,
    ADD COLUMN used_at timestamp with time zone;

CREATE TABLE mira_memory_chunks (
    memory_id uuid NOT NULL,
    ordinal integer NOT NULL,
    owner text NOT NULL,
    version integer NOT NULL,
    title text NOT NULL,
    content text NOT NULL,
    words tsvector GENERATED ALWAYS AS (
        setweight(to_tsvector('simple'::regconfig, title), 'A')
        || setweight(to_tsvector('norwegian'::regconfig, title), 'A')
        || setweight(to_tsvector('english'::regconfig, title), 'A')
        || setweight(to_tsvector('simple'::regconfig, content), 'C')
        || setweight(to_tsvector('norwegian'::regconfig, content), 'C')
        || setweight(to_tsvector('english'::regconfig, content), 'C')
    ) STORED NOT NULL,
    model text,
    embedding vectors.halfvec(1536),
    CONSTRAINT mira_memory_chunks_pkey PRIMARY KEY (memory_id, ordinal),
    CONSTRAINT mira_memory_chunks_memory_id_fkey FOREIGN KEY (memory_id)
        REFERENCES mira_memory(id) ON DELETE CASCADE
);

CREATE INDEX mira_memory_chunks_words ON mira_memory_chunks USING gin (words);
CREATE INDEX mira_memory_chunks_embedding ON mira_memory_chunks
    USING hnsw (embedding vectors.halfvec_cosine_ops);
CREATE INDEX mira_memory_chunks_pending ON mira_memory_chunks USING btree (memory_id)
    WHERE embedding IS NULL;
CREATE INDEX mira_memory_deleted ON mira_memory USING btree (deleted_at)
    WHERE deleted_at IS NOT NULL;
