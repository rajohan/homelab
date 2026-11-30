import type { SQL } from "bun";

/** Mark internal files for physical removal seven days after their work finishes.
 * @param client - Executor database connection. The existing file cleanup unlinks marked files.
 * @returns Completion after committing one bounded batch of deletion intents.
 */
export async function expireMiraWorkFiles(client: SQL): Promise<void> {
    await client.begin(async (query) => {
        const cutoff = query`now() - interval '7 days'`;
        const due = query`
            (a.work_run_id IS NOT NULL OR a.work_job_id IS NOT NULL)
            AND a.deleted_at IS NULL AND a.ready_at <= ${cutoff}
            AND NOT EXISTS (
                SELECT 1 FROM mira_runs r WHERE r.id=a.work_run_id AND r.owner=a.owner
                AND (r.state IN ('queued','running') OR r.finished_at IS NULL OR r.finished_at > ${cutoff})
            )
            AND NOT EXISTS (
                SELECT 1 FROM mira_daytona_jobs j WHERE j.owner=a.owner
                AND (j.id=a.work_job_id OR j.content->'inputs' @> jsonb_build_array(jsonb_build_object('id',a.id::text)))
                AND (j.state IN ('draft','queued','running') OR j.cleanup='pending' OR j.updated_at > ${cutoff})
            )
            AND NOT EXISTS (
                SELECT 1 FROM mira_code_publications p WHERE p.owner=a.owner AND p.content->'edits'->>'id'=a.id::text
                AND (p.state IN ('draft','queued','publishing','needs_attention') OR p.updated_at > ${cutoff})
            )
            AND NOT EXISTS (
                SELECT 1 FROM mira_publications p WHERE p.owner=a.owner
                AND p.content->'files' @> jsonb_build_array(jsonb_build_object('id',a.id::text))
                AND (p.state IN ('draft','queued','publishing','needs_attention') OR p.updated_at > ${cutoff})
            )
            AND NOT EXISTS (
                SELECT 1 FROM mira_mail_drafts m WHERE m.owner=a.owner
                AND m.content->'attachments' @> jsonb_build_array(jsonb_build_object('id',a.id::text))
                AND (m.state IN ('draft','queued','sending','needs_attention') OR m.updated_at > ${cutoff})
            )`;
        const files = await query<{ id: string }[]>`
            SELECT a.id FROM mira_attachments a WHERE ${due}
            ORDER BY a.created_at,a.id LIMIT 20 FOR UPDATE OF a SKIP LOCKED`;
        if (files.length === 0) return;
        // New references take a shared file lock. Recheck on a fresh snapshot
        // after acquiring the rows, before committing a durable deletion intent.
        await query`UPDATE mira_attachments a SET deleted_at=now(), name='Deleted file'
            WHERE a.id IN ${query(files.map((file) => file.id))} AND ${due}`;
    });
}
