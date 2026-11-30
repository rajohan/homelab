ALTER TABLE "mira_attachments" ADD COLUMN "work_run_id" uuid;--> statement-breakpoint
ALTER TABLE "mira_attachments" ADD COLUMN "work_job_id" uuid;--> statement-breakpoint
CREATE INDEX "mira_work_file_expiry" ON "mira_attachments" ("created_at","id") WHERE ("work_run_id" IS NOT NULL OR "work_job_id" IS NOT NULL) AND "deleted_at" IS NULL;
--> statement-breakpoint
-- Only classify files produced by a known writer. A deleted chat has lost its
-- message-to-file links, so preserve any file that could have been shared there.
WITH produced AS (
    SELECT t.file_change->>'patchId' AS file_id,r.owner,r.id AS run_id,NULL::uuid AS job_id
    FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id
    WHERE t.tool='mira_workspace_edit' AND t.file_change ? 'patchId'
    UNION ALL
    SELECT f->>'id',j.owner,NULL::uuid,j.id
    FROM mira_daytona_jobs j CROSS JOIN LATERAL jsonb_array_elements(
        CASE WHEN jsonb_typeof(j.files)='array' THEN j.files ELSE '[]'::jsonb END
    ) f
)
UPDATE mira_attachments a SET work_run_id=p.run_id,work_job_id=p.job_id
FROM produced p
WHERE p.owner=a.owner AND p.file_id=a.id::text AND a.ready_at IS NOT NULL AND a.deleted_at IS NULL
AND NOT EXISTS (
    SELECT 1 FROM mira_conversations c WHERE c.owner=a.owner AND c.deleted_at>=a.created_at
)
AND NOT EXISTS (
    SELECT 1 FROM mira_messages m JOIN mira_conversations c ON c.id=m.conversation_id
    WHERE c.owner=a.owner AND m.attachment_ids @> jsonb_build_array(a.id::text)
);
--> statement-breakpoint
-- A delivered file belongs to the operator permanently, including after the message is deleted.
CREATE FUNCTION keep_mira_message_files() RETURNS trigger LANGUAGE plpgsql AS $$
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
--> statement-breakpoint
CREATE TRIGGER keep_mira_message_files AFTER INSERT OR UPDATE OF attachment_ids ON mira_messages
FOR EACH ROW WHEN (jsonb_array_length(NEW.attachment_ids)>0) EXECUTE FUNCTION keep_mira_message_files();
