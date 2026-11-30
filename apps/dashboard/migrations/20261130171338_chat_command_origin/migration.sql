ALTER TABLE "mira_daytona_jobs" ADD COLUMN "source_receipt_id" uuid;--> statement-breakpoint
ALTER TABLE "mira_daytona_jobs" ADD CONSTRAINT "mira_daytona_jobs_source_receipt_id_mira_tool_receipts_id_fkey" FOREIGN KEY ("source_receipt_id") REFERENCES "mira_tool_receipts"("id") ON DELETE SET NULL;--> statement-breakpoint
-- Preserve the origin of an outstanding proposal when exactly one recorded receipt identifies its current content.
UPDATE mira_daytona_jobs j
SET source_receipt_id = original.receipt_id
FROM (
    SELECT job.id, min(t.id::text)::uuid AS receipt_id
    FROM mira_daytona_jobs job
    JOIN mira_runs r ON r.owner=job.owner AND r.conversation_id=job.conversation_id
    JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner AND c.deleted_at IS NULL
    JOIN mira_tool_receipts t ON t.run_id=r.id
    WHERE job.state IN ('draft','queued','running','needs_attention') AND job.content_hash<>''
        AND r.manual AND r.automation_id IS NULL
        AND t.tool IN ('mira_code_run','mira_code_check','mira_code_edit','mira_code_read_sources')
        AND t.proposal->>'kind'='job' AND t.proposal->>'id'=job.id::text
        AND t.proposal->>'contentHash'=job.content_hash
    GROUP BY job.id
    HAVING count(*)=1
) original
WHERE j.id=original.id;
