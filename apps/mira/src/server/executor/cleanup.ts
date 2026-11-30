import type { SQL } from "bun";

import { cleanupMiraBrowserCommands } from "../data/browserCommands";
import { cleanupMiraComputerCommands } from "../data/computerCommands";
import { cleanupMiraComputers } from "../data/computers";
import { auditMira } from "../data/context";
import { cleanupMiraFiles } from "../data/files";
import { cleanupMiraMailEvents } from "../data/mailLimits";
import type { CodexRuntime } from "../runtime/codexRuntime";
import { cleanupMiraScratch } from "./scratch";

/**
 * Retry provider-history cleanup after product content is deleted, without raw database edits.
 * @param client - Dedicated executor pool.
 * @param runtime - Fresh connection that has not loaded any conversation.
 * @returns Number of deletion receipts committed; failures leave the reference pending.
 */
export async function cleanupMiraConversations(
    client: SQL,
    runtime: Pick<CodexRuntime, "deleteThread">
): Promise<number> {
    const rows = await client<
        { id: string; owner: string; providerThread: string }[]
    >`SELECT id, owner, provider_thread AS "providerThread" FROM mira_conversations c WHERE deleted_at IS NOT NULL AND provider_thread IS NOT NULL AND (provider_purge_retry_at IS NULL OR provider_purge_retry_at <= now()) AND NOT EXISTS (SELECT 1 FROM mira_runs r WHERE r.conversation_id = c.id AND r.state IN ('queued','running')) ORDER BY deleted_at, id LIMIT 20`;
    let deleted = 0;
    let failed = false;
    const retired = await client<{ id: string; threadId: string }[]>`
        SELECT c.id, item.value AS "threadId" FROM mira_conversations c,
        LATERAL jsonb_array_elements_text(c.provider_retired_threads) item(value)
        WHERE (c.provider_thread IS NULL OR c.provider_thread<>item.value)
        AND (c.provider_purge_retry_at IS NULL OR c.provider_purge_retry_at<=now())
        AND NOT EXISTS(SELECT 1 FROM mira_runs r WHERE r.conversation_id=c.id AND r.state IN ('queued','running'))
        ORDER BY c.id LIMIT 20`;
    for (const row of retired) {
        try {
            await runtime.deleteThread(row.threadId);
            await client`UPDATE mira_conversations SET provider_retired_threads=provider_retired_threads - ${row.threadId},provider_purge_retry_at=CASE WHEN provider_retired_threads - ${row.threadId}='[]'::jsonb AND (deleted_at IS NULL OR provider_thread IS NULL) THEN NULL ELSE provider_purge_retry_at END WHERE id=${row.id} AND (provider_thread IS NULL OR provider_thread<>${row.threadId})`;
            deleted++;
        } catch {
            await client`UPDATE mira_conversations SET provider_purge_retry_at=now()+interval '5 minutes' WHERE id=${row.id}`;
            failed = true;
        }
    }
    for (const row of rows) {
        try {
            await runtime.deleteThread(row.providerThread);
            await client.begin(async (query) => {
                const updated = await query<
                    { id: string }[]
                >`UPDATE mira_conversations SET provider_thread = NULL, provider_policy_hash = NULL, provider_context_ready = false, provider_purge_retry_at = CASE WHEN provider_retired_threads='[]'::jsonb THEN NULL ELSE provider_purge_retry_at END WHERE id = ${row.id} AND deleted_at IS NOT NULL AND provider_thread = ${row.providerThread} RETURNING id`;
                if (updated.length > 0)
                    await auditMira(
                        query,
                        { owner: row.owner, actor: "mira:cleanup" },
                        "conversation.provider_deleted",
                        row.id
                    );
            });
            deleted++;
        } catch {
            await client`UPDATE mira_conversations SET provider_purge_retry_at=now()+interval '5 minutes' WHERE id=${row.id} AND deleted_at IS NOT NULL AND provider_thread=${row.providerThread}`;
            failed = true;
        }
    }
    if (failed)
        throw new Error(
            "Some provider history could not be deleted; references remain pending for retry."
        );
    return deleted;
}

/**
 * Reconcile provider history and local deleted content independently.
 * @param options - Product pool, optional connected provider, shared uploads and isolated Mira home.
 * @returns Whether all available cleanup steps succeeded; one failure never suppresses the others.
 */
export async function cleanupMiraResources(options: {
    client: SQL;
    runtime?: Pick<CodexRuntime, "deleteThread"> | undefined;
    filesDirectory?: string | undefined;
    home: string;
}): Promise<boolean> {
    const outcomes = await Promise.allSettled([
        cleanupMiraMailEvents(options.client),
        cleanupMiraComputerCommands(options.client),
        cleanupMiraComputers(options.client),
        cleanupMiraBrowserCommands(options.client),
        options.client`UPDATE mira_tool_receipts SET proposal=NULL,state='expired',message='The proposed change expired without approval.',finished_at=now() WHERE state='awaiting_approval' AND created_at <= now()-interval '24 hours'`,
        options.runtime
            ? cleanupMiraConversations(options.client, options.runtime)
            : Promise.resolve(0),
        cleanupMiraFiles(options.client, options.filesDirectory),
        cleanupMiraScratch(options.home),
    ]);
    return outcomes.every((outcome) => outcome.status === "fulfilled");
}
