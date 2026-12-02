import type {
    MiraChatCommand,
    MiraChatCommandOutput,
} from "@homelab/contracts/miraChatCommand";

import type { ProviderActivity } from "../runtime/providerActivity";
import type { MiraContext, MiraQuery } from "./context";
import { MiraFailure } from "./context";
import type { MiraClaim } from "./queue";

/** Persist a terminal provider observation once for its live, owned chat or task turn.
 * @param sql - Executor connection or current transaction.
 * @param run - Service-owned chat or task run and lease.
 * @param turnId - Acknowledged provider turn.
 * @param item - Display projection of a completed item, never an action to dispatch.
 */
export async function recordProviderActivity(
    sql: MiraQuery,
    run: Pick<MiraClaim, "id" | "owner" | "leaseToken">,
    turnId: string,
    item: ProviderActivity
) {
    const hash = new Bun.CryptoHasher("sha256")
        .update(JSON.stringify([turnId, item.id]))
        .digest("hex");
    await sql`INSERT INTO mira_tool_receipts (id,run_id,call_id,tool,read_only,input_hash,state,command_record,agent_thread_id,finished_at)
        SELECT ${Bun.randomUUIDv7()},r.id,${"provider:" + hash},${item.tool},${item.tool === "web_search"},${hash},${item.state},${JSON.stringify(item.record)}::text::jsonb,${item.agentThreadId ?? null},clock_timestamp()
        FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
        WHERE r.id=${run.id} AND r.owner=${run.owner} AND r.manual AND r.automation_id IS NULL
        AND r.state='running' AND NOT r.cancel_requested AND r.provider_turn=${turnId} AND r.lease_token=${run.leaseToken}
        AND r.lease_expires_at>clock_timestamp() AND c.deleted_at IS NULL AND c.archived_at IS NULL
        FOR SHARE OF c,r ON CONFLICT (run_id,call_id) DO NOTHING`;
}

/** Read a bounded page of visible activity from one owned run.
 * @param context - Authenticated operator context.
 * @param input - Run, activity category and optional older-item cursor.
 * @returns Chronological rows, an older cursor and the full category count.
 */
export async function readChatActivity(
    context: MiraContext,
    input: {
        id: string;
        kind: "tools" | "notes" | "timeline";
        agentThreadId?: string | undefined;
        before?: string | undefined;
    }
) {
    const [run] = await context.client<
        { id: string }[]
    >`SELECT r.id FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id WHERE r.id=${input.id} AND r.owner=${context.owner} AND c.owner=${context.owner} AND c.deleted_at IS NULL`;
    if (!run) throw new MiraFailure("NOT_FOUND", "Run not found.");
    const sql = context.client;
    const tools = sql`SELECT id,'tool' AS kind,tool,state,ARRAY[message] AS messages,created_at,
        file_change->>'path' AS "filePath", command_record - ARRAY['stdout','stderr','log'] AS command
        FROM mira_tool_receipts WHERE run_id=${input.id} AND (${input.agentThreadId ?? null}::uuid IS NULL OR agent_thread_id=${input.agentThreadId ?? null})`;
    // Older runs joined standalone provider headings with blank lines in one stored note.
    // Leave prose, lists and other multi-paragraph Markdown intact.
    const joinedHeadings = String.raw`^\*\*[^*\n]+\*\*(\n\n\*\*[^*\n]+\*\*)+$`;
    const notes = sql`SELECT id,'note' AS kind,'Work note' AS tool,'succeeded' AS state,
        CASE WHEN content ~ ${joinedHeadings} THEN string_to_array(content, E'\\n\\n') ELSE ARRAY[content] END AS messages,created_at,
        NULL::text AS "filePath",NULL::jsonb AS command FROM mira_work_notes WHERE run_id=${input.id} AND ${input.agentThreadId ?? null}::uuid IS NULL`;
    const events = { tools, notes, timeline: sql`${tools} UNION ALL ${notes}` }[
        input.kind
    ];
    const rows = await context.client<
        {
            id: string;
            kind: "tool" | "note";
            tool: string;
            state: string;
            messages: (string | null)[];
            filePath: string | null;
            command: MiraChatCommand | null;
            createdAt: string;
        }[]
    >`WITH events AS NOT MATERIALIZED (${events}) SELECT id,kind,tool,state,messages,"filePath",command,created_at::text AS "createdAt" FROM events WHERE (${input.before ?? null}::uuid IS NULL OR (created_at,id)<(SELECT created_at,id FROM events WHERE id=${input.before ?? null}::uuid)) ORDER BY created_at DESC,id DESC LIMIT 31`;
    const [count] = await context.client<
        { total: number }[]
    >`SELECT coalesce(sum(cardinality(messages)),0)::int AS total FROM (${events}) e`;
    const page = rows.slice(0, 30);
    return {
        rows: page.toReversed().flatMap(({ messages, ...row }) =>
            messages.map((message, index) => ({
                ...row,
                message,
                id: index === 0 ? row.id : `${row.id}:${index}`,
            }))
        ),
        total: count?.total ?? 0,
        nextCursor: rows.length > 30 ? page.at(-1)!.id : null,
    };
}

/** Load only the saved display streams of an exact receipt in an owned, visible chat or task.
 * @param context - Signed-in dashboard operator.
 * @param input - Run ID and the expanded receipt's ID.
 * @returns Plain text bounded and filtered before it reached storage.
 */
export async function readActivityCommand(
    context: MiraContext,
    input: { id: string; receiptId: string }
): Promise<MiraChatCommandOutput> {
    const [row] = await context.client<
        MiraChatCommandOutput[]
    >`SELECT t.command_record->>'stdout' AS stdout,
        t.command_record->>'stderr' AS stderr,t.command_record->>'log' AS log FROM mira_tool_receipts t
        JOIN mira_runs r ON r.id=t.run_id JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
        WHERE c.deleted_at IS NULL AND r.manual AND r.automation_id IS NULL AND r.owner=${context.owner}
        AND r.id=${input.id} AND t.id=${input.receiptId} AND t.command_record IS NOT NULL`;
    if (!row) throw new MiraFailure("NOT_FOUND", "Command output is unavailable.");
    return row;
}
