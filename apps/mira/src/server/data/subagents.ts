import { type MiraContext, MiraFailure, type MiraQuery } from "./context";
import type { MiraClaim } from "./queue";

export interface AgentMessage {
    turnId: string;
    itemId: string;
    role: "user" | "assistant";
    content: string;
    position?: number;
}

export interface AgentMessageCursor {
    turn: string;
    position: number;
    id: string;
}

/** Public Codex child-thread fields, projected only from a verified direct child of the active turn. */
export interface AgentUpdate {
    threadId: string;
    name?: string;
    model?: string;
    effort?: string;
    messages?: AgentMessage[];
    state?: "running" | "completed" | "interrupted" | "failed";
    assignment?: string;
    reply?: string;
}

/** Save a display update while its owning conversation and parent lease are live.
 * @param query - Executor connection.
 * @param run - Owning run and lease.
 * @param turnId - Acknowledged parent provider turn.
 * @param item - Public lifecycle, assignment or message from the verified child.
 */
export async function recordSubagent(
    query: MiraQuery,
    run: Pick<MiraClaim, "id" | "owner" | "leaseToken">,
    turnId: string,
    item: AgentUpdate
) {
    const messages = (item.messages ?? []).map((m) => ({
        id: Bun.randomUUIDv7(),
        turn: m.turnId,
        item: m.itemId,
        role: m.role,
        content: m.content,
        position: m.position ?? null,
    }));
    await query`WITH agent AS (INSERT INTO mira_subagents(id,run_id,thread_id,name,model,effort,state,assignment,reply)
        SELECT ${Bun.randomUUIDv7()},r.id,${item.threadId},${item.name ?? "Subagent"},${item.model ?? null},${item.effort ?? null},${item.state ?? "running"},${item.assignment ?? null},${item.reply ?? null}
        FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
        WHERE r.id=${run.id} AND r.owner=${run.owner} AND r.manual AND r.automation_id IS NULL AND r.provider_turn=${turnId}
        AND r.state='running' AND NOT r.cancel_requested AND r.lease_token=${run.leaseToken} AND r.lease_expires_at>clock_timestamp()
        AND c.deleted_at IS NULL AND c.archived_at IS NULL FOR SHARE OF c,r
        ON CONFLICT(run_id,thread_id) DO UPDATE SET name=coalesce(${item.name ?? null},mira_subagents.name),model=coalesce(excluded.model,mira_subagents.model),effort=coalesce(excluded.effort,mira_subagents.effort),
        state=CASE WHEN ${item.state ?? null}::text='completed' AND mira_subagents.state IN ('interrupted','failed') THEN mira_subagents.state ELSE coalesce(${item.state ?? null},mira_subagents.state) END,assignment=coalesce(mira_subagents.assignment,excluded.assignment),
        reply=coalesce(excluded.reply,mira_subagents.reply),updated_at=clock_timestamp() RETURNING id)
        INSERT INTO mira_subagent_messages(id,agent_id,provider_turn,provider_item,position,role,content)
        SELECT m.id,agent.id,m.turn,m.item,coalesce(m.position,2147483647),m.role,m.content FROM agent CROSS JOIN
        jsonb_to_recordset(${JSON.stringify(messages)}::text::jsonb) AS m(id uuid,turn text,item text,position integer,role text,content text)
        ON CONFLICT(agent_id,provider_turn,provider_item) DO UPDATE SET
        position=least(mira_subagent_messages.position,excluded.position),content=excluded.content
        WHERE mira_subagent_messages.position>excluded.position OR mira_subagent_messages.content IS DISTINCT FROM excluded.content`;
}

function displayedState(query: MiraQuery) {
    return query`CASE WHEN a.state='running' AND (r.state<>'running' OR r.cancel_requested) THEN 'ended' ELSE a.state END`;
}

/** Page child threads in an owned chat without loading replies into the parent transcript.
 * @param context - Signed-in owner.
 * @param input - Conversation ID and optional older tab cursor.
 * @returns Stable IDs and tab labels, newest first.
 */
export async function listSubagents(
    context: MiraContext,
    input: { id: string; before?: string | undefined }
) {
    const rows = await context.client<
        { id: string; name: string; state: string }[]
    >`SELECT a.id,a.name,${displayedState(context.client)} AS state FROM mira_subagents a JOIN mira_runs r ON r.id=a.run_id JOIN mira_conversations c ON c.id=r.conversation_id
        WHERE c.id=${input.id} AND c.owner=${context.owner} AND r.owner=c.owner AND c.deleted_at IS NULL AND (${input.before ?? null}::uuid IS NULL OR a.id<${input.before ?? null}::uuid)
        ORDER BY a.id DESC LIMIT 25`;
    const page = rows.slice(0, 24);
    return { rows: page, nextCursor: rows.length > 24 ? page.at(-1)!.id : null };
}

/** Read one selected subagent inside its original conversation.
 * @param context - Signed-in owner.
 * @param input - Exact conversation and subagent IDs.
 * @returns The last observed state and public output. A closed parent cannot leave an agent displayed as running.
 */
export async function readSubagent(
    context: MiraContext,
    input: { id: string; agent: string; after?: AgentMessageCursor | undefined }
) {
    const [row] = await context.client<
        {
            id: string;
            runId: string;
            threadId: string;
            name: string;
            model: string | null;
            effort: string | null;
            state: string;
            assignment: string | null;
            reply: string | null;
        }[]
    >`
        SELECT a.id,a.run_id AS "runId",a.thread_id AS "threadId",a.name,a.model,a.effort,${displayedState(context.client)} AS state,
            CASE WHEN NOT EXISTS (SELECT 1 FROM mira_subagent_messages m WHERE m.agent_id=a.id AND m.role='user') THEN a.assignment END AS assignment,
            CASE WHEN NOT EXISTS (SELECT 1 FROM mira_subagent_messages m WHERE m.agent_id=a.id AND m.role='assistant') THEN a.reply END AS reply
        FROM mira_subagents a JOIN mira_runs r ON r.id=a.run_id JOIN mira_conversations c ON c.id=r.conversation_id
        WHERE a.id=${input.agent} AND c.id=${input.id} AND c.owner=${context.owner} AND r.owner=c.owner AND c.deleted_at IS NULL`;
    if (!row) throw new MiraFailure("NOT_FOUND", "Subagent not found.");
    const after = input.after;
    const page = await context.client<
        {
            id: string;
            turn: string;
            position: number;
            role: "user" | "assistant";
            content: string;
        }[]
    >`
        SELECT m.id,m.provider_turn AS turn,m.position,m.role,m.content FROM mira_subagent_messages m
        JOIN mira_subagents a ON a.id=m.agent_id JOIN mira_runs r ON r.id=a.run_id JOIN mira_conversations c ON c.id=r.conversation_id
        WHERE a.id=${row.id} AND r.owner=${context.owner} AND c.id=${input.id} AND c.owner=r.owner AND c.deleted_at IS NULL
        AND (${after?.id ?? null}::uuid IS NULL OR (m.provider_turn,m.position,m.id)>(${after?.turn ?? null}::text,${after?.position ?? null}::integer,${after?.id ?? null}::uuid))
        ORDER BY m.provider_turn,m.position,m.id LIMIT 25`;
    const messages = page.slice(0, 24);
    const last = messages.at(-1);
    return {
        ...row,
        messages,
        nextCursor:
            page.length > messages.length && last
                ? { turn: last.turn, position: last.position, id: last.id }
                : null,
    };
}
