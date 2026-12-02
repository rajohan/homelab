import {
    type MiraChatSettings,
    type MiraConversation,
    type miraConversationPageSchema,
    miraDefaultCodeTarget,
    type MiraMessage,
    type miraMessageInputSchema,
    type MiraRun,
    type MiraWorkspaceRequest,
} from "@homelab/contracts/mira";
import type * as v from "valibot";

import { retireBrowserCommands } from "./browserRetirement";
import { miraQueueAvailable } from "./capacity";
import { retireComputerCommands } from "./computerCommands";
import {
    auditMira,
    lockMiraProposals,
    type MiraContext,
    MiraFailure,
    type MiraQuery,
    miraTransaction,
    requireTask,
} from "./context";
import { readMessageParts } from "./historyMessages";
import { unreviewedTaskRun } from "./taskRecovery";

// Conversation mutations already hold the conversation row. Use a nonblocking
// task admission lock so a task start waiting for this row cannot deadlock us.
async function linkedTaskForSend(
    query: MiraQuery,
    owner: string,
    conversationId: string
) {
    const tasks = await query<
        { id: string; assignee: string; status: string; deleted: boolean }[]
    >`WITH linked AS ((SELECT id FROM mira_tasks WHERE owner=${owner} AND conversation_id=${conversationId} AND deleted_at IS NULL ORDER BY id LIMIT 2) UNION (SELECT DISTINCT task_id AS id FROM mira_runs WHERE owner=${owner} AND conversation_id=${conversationId} AND task_id IS NOT NULL ORDER BY task_id LIMIT 2)) SELECT t.id,t.assignee,t.status,t.deleted_at IS NOT NULL AS deleted FROM linked l JOIN mira_tasks t ON t.id=l.id AND t.owner=${owner} ORDER BY t.id LIMIT 2 FOR SHARE OF t`;
    if (tasks.length > 1)
        throw new MiraFailure(
            "CONFLICT",
            "This conversation is linked to multiple tasks. Start a separate conversation for the intended task.",
            false
        );
    const task = tasks[0];
    if (!task) return;
    if (task.deleted)
        throw new MiraFailure(
            "PRECONDITION_FAILED",
            "This conversation belongs to a deleted task. Start a separate conversation before continuing.",
            false
        );
    const [lock] = await query<
        { acquired: boolean }[]
    >`SELECT pg_try_advisory_xact_lock(hashtextextended(${`mira:task:${owner}:${task.id}`}, 0)) AS acquired`;
    if (!lock?.acquired)
        throw new MiraFailure(
            "CONFLICT",
            "Task admission is busy. Retry after the current task action finishes."
        );
    if (task.assignee !== "mira" || task.status === "done" || task.status === "blocked")
        throw new MiraFailure(
            "PRECONDITION_FAILED",
            "Assign the linked unfinished task to Mira before continuing, or start a separate conversation.",
            false
        );
    if (await unreviewedTaskRun(query, owner, task.id))
        throw new MiraFailure(
            "PRECONDITION_FAILED",
            "Review the uncertain run on the linked task before continuing. Previous actions will not be replayed automatically."
        );
    return task.id;
}

/**
 * Search owned chats, keeping automatic-only conversations in run history.
 * A human follow-up promotes an automatic conversation into the chat list.
 * @param context - Authenticated product context.
 * @param input - Search, archive state and cursor.
 * @returns A bounded conversation page.
 */
export async function listConversations(
    context: MiraContext,
    input: v.InferOutput<typeof miraConversationPageSchema>
) {
    const rows = await context.client<
        MiraConversation[]
    >`SELECT c.id, c.title, c.version, c.archived_at::text AS "archivedAt", c.created_at::text AS "createdAt", to_char(c.updated_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS "updatedAt" FROM mira_conversations c WHERE c.owner = ${context.owner} AND c.deleted_at IS NULL AND (c.archived_at IS NOT NULL) = ${input.archived}
    AND (NOT EXISTS (SELECT 1 FROM mira_runs r WHERE r.conversation_id=c.id AND NOT r.manual)
        OR EXISTS (SELECT 1 FROM mira_runs r WHERE r.conversation_id=c.id AND r.manual)) AND (${input.before?.id ?? null}::uuid IS NULL OR (c.updated_at,c.id)<(${input.before?.updatedAt ?? null}::timestamptz,${input.before?.id ?? null}::uuid)) AND (strpos(lower(c.title), lower(${input.search})) > 0 OR EXISTS (SELECT 1 FROM mira_messages m WHERE m.conversation_id = c.id AND strpos(lower(m.content), lower(${input.search})) > 0)) ORDER BY c.updated_at DESC,c.id DESC LIMIT 30`;
    const last = rows.at(-1);
    return {
        rows,
        nextCursor:
            rows.length === 30 && last
                ? { id: last.id, updatedAt: last.updatedAt }
                : null,
    };
}

/**
 * Create a product conversation independently of any provider session.
 * @param context - Authenticated product context.
 * @param title - Validated initial title.
 * @param requestedId - Optional stable identifier used when the first message is retried.
 * @returns The product ID, which remains stable across runtime replacements.
 */
export async function createConversation(
    context: MiraContext,
    title: string,
    requestedId?: string
) {
    return context.client.begin(async (query) => {
        const id = requestedId ?? Bun.randomUUIDv7();
        const [inserted] = await query<
            { id: string }[]
        >`INSERT INTO mira_conversations (id, owner, title) VALUES (${id}, ${context.owner}, ${title}) ON CONFLICT (id) DO NOTHING RETURNING id`;
        if (inserted) await auditMira(query, context, "conversation.created", id);
        else {
            const [owned] = await query<
                { id: string }[]
            >`SELECT id FROM mira_conversations WHERE id = ${id} AND owner = ${context.owner} AND deleted_at IS NULL AND archived_at IS NULL`;
            if (!owned)
                throw new MiraFailure("NOT_FOUND", "Conversation is unavailable.");
        }
        return { id };
    });
}

/**
 * Read a conversation's durable streaming text and current run after reconnecting.
 * @param context - Authenticated product context.
 * @param id - Owned conversation reference.
 * @param before - Optional older-message cursor.
 * @returns Conversation metadata, ordered messages and the latest execution.
 */
export async function readConversation(
    context: MiraContext,
    id: string,
    before?: string
) {
    const [conversation] = await context.client<
        (MiraConversation & { settings: MiraChatSettings })[]
    >`SELECT id, title, version, settings-'executionTarget' AS settings, archived_at::text AS "archivedAt", created_at::text AS "createdAt", updated_at::text AS "updatedAt" FROM mira_conversations WHERE id = ${id} AND owner = ${context.owner} AND deleted_at IS NULL`;
    if (!conversation) throw new MiraFailure("NOT_FOUND", "Conversation not found.");
    const parts = await readMessageParts(context.client, context.owner, id, {
        limit: 50,
        ...(before ? { before } : {}),
    });
    const replies = parts
        .filter(
            (part) => part.role === "assistant" && part.sourceMessageId === part.partId
        )
        .map((part) => part.partId);
    const historic =
        replies.length > 0
            ? await context.client<
                  { messageId: string; runId: string; tools: boolean; notes: boolean }[]
              >`SELECT r.assistant_message_id AS "messageId",r.id AS "runId",
        EXISTS(SELECT 1 FROM mira_tool_receipts t WHERE t.run_id=r.id) AS tools,
        EXISTS(SELECT 1 FROM mira_work_notes n WHERE n.run_id=r.id) AS notes
        FROM mira_runs r WHERE r.owner=${context.owner} AND r.conversation_id=${id}
        AND r.assistant_message_id IN (SELECT value::uuid FROM jsonb_array_elements_text(${JSON.stringify(replies)}::text::jsonb))`
            : [];
    const activity = new Map(
        historic
            .filter((row) => row.tools || row.notes)
            .map(({ messageId, ...detail }) => [messageId, detail])
    );
    const rows: MiraMessage[] = parts.map(
        ({ partId, role, content, state, attachmentIds, createdAt }) => ({
            id: partId,
            ...(activity.has(partId) && { activity: activity.get(partId)! }),
            role,
            content,
            state,
            attachmentIds,
            createdAt,
        })
    );
    const [run] = await context.client<
        (MiraRun &
            Pick<MiraChatSettings, "model" | "effort" | "serviceTier"> & {
                settingsResolved: boolean;
                workspaceRequest: MiraWorkspaceRequest | null;
            })[]
    >`SELECT id, manual, workspace_request AS "workspaceRequest", coalesce(effective_settings->>'model',settings->>'model') AS model,
          coalesce(effective_settings,settings)->>'effort' AS effort,
          coalesce(effective_settings,settings)->>'serviceTier' AS "serviceTier",
          effective_settings IS NOT NULL AS "settingsResolved",
          conversation_id AS "conversationId", automation_id AS "automationId", task_id AS "taskId", activity, state, cancel_requested AS "cancelRequested", message, created_at::text AS "createdAt", started_at::text AS "startedAt", finished_at::text AS "finishedAt" FROM mira_runs WHERE conversation_id = ${id} ORDER BY id DESC LIMIT 1`;
    const tools = run
        ? await context.client<
              {
                  id: string;
                  tool: string;
                  state: string;
                  message: string | null;
                  createdAt: string;
                  finishedAt: string | null;
              }[]
          >`SELECT id, tool, state, message, created_at::text AS "createdAt", finished_at::text AS "finishedAt" FROM mira_tool_receipts WHERE run_id = ${run.id} ORDER BY created_at DESC, id DESC LIMIT 32`
        : [];
    return {
        conversation,
        tools: tools.toReversed(),
        messages: rows.toReversed(),
        run: run ?? null,
        nextCursor: rows.length === 50 ? rows.at(-1)!.id : null,
    };
}

/** Hash message content for retries; the device hint is only routing metadata.
 * @param input - Validated chat message with an optional device hint.
 * @returns The stable request hash used by manual messages and queued follow-ups.
 */
export function miraMessageHash(input: v.InferOutput<typeof miraMessageInputSchema>) {
    const message = { ...input };
    delete message.sourceComputer;
    return new Bun.CryptoHasher("sha256").update(JSON.stringify(message)).digest("hex");
}

/**
 * Enqueue a durable turn once while serializing competing conversation mutations.
 * @param query - Transaction held by the caller.
 * @param context - Verified human or scheduler actor.
 * @param input - Validated user message and idempotency key.
 * @param source - Internal execution policy, never supplied by public chat input.
 * @returns The durable run ID, including on an identical request retry.
 */
export async function enqueueTurn(
    query: MiraQuery,
    context: Pick<MiraContext, "owner" | "actor">,
    input: v.InferOutput<typeof miraMessageInputSchema>,
    source: {
        automationId?: string;
        taskId?: string;
        budgetSeconds?: number;
        manual?: boolean;
        requestHash?: string;
        userMessageId?: string;
        daytonaRequested?: boolean;
    } = {}
) {
    if (source.taskId)
        await query`SELECT pg_advisory_xact_lock(hashtextextended(${`mira:task:${context.owner}:${source.taskId}`}, 0))`;
    const requestKey = `${context.owner}:${input.requestId}`;
    const hash = source.requestHash ?? miraMessageHash(input);
    // Explicit task admission already serializes requests and can hold the conversation row.
    if (!source.taskId)
        await query`SELECT pg_advisory_xact_lock(hashtextextended(${`mira:request:${requestKey}`},0))`;
    const [existing] = await query<
        { id: string; requestHash: string }[]
    >`SELECT id, request_hash AS "requestHash" FROM mira_runs WHERE request_key = ${requestKey}`;
    if (existing) {
        if (existing.requestHash !== hash)
            throw new MiraFailure(
                "CONFLICT",
                "This request identifier already belongs to another message."
            );
        return { id: existing.id };
    }
    const [conversation] = await query<
        { id: string; settings: MiraChatSettings }[]
    >`SELECT id, settings FROM mira_conversations WHERE id = ${input.conversationId} AND owner = ${context.owner} AND deleted_at IS NULL AND archived_at IS NULL FOR UPDATE`;
    if (!conversation)
        throw new MiraFailure("NOT_FOUND", "Open an active conversation before sending.");
    if (source.taskId) {
        const otherLinks = await query<
            { id: string }[]
        >`SELECT t.id FROM mira_tasks t WHERE t.owner = ${context.owner} AND t.id <> ${source.taskId} AND ((t.deleted_at IS NULL AND t.conversation_id = ${input.conversationId}) OR EXISTS(SELECT 1 FROM mira_runs r WHERE r.conversation_id=${input.conversationId} AND r.owner=${context.owner} AND r.task_id=t.id)) LIMIT 1`;
        if (otherLinks.length > 0)
            throw new MiraFailure(
                "CONFLICT",
                "This conversation is linked to multiple tasks. Start a separate conversation for the intended task.",
                false
            );
    }
    const taskId =
        source.taskId ??
        (await linkedTaskForSend(query, context.owner, input.conversationId));
    const active = await query<
        { id: string }[]
    >`SELECT id FROM mira_runs WHERE conversation_id = ${input.conversationId} AND state IN ('queued','running')`;
    if (active[0])
        throw new MiraFailure(
            "CONFLICT",
            "Wait for the current reply or stop it before sending another message."
        );
    if (taskId) {
        await requireTask(query, context.owner, taskId);
        const busyTask = await query<
            { id: string }[]
        >`SELECT id FROM mira_runs WHERE task_id = ${taskId} AND owner = ${context.owner} AND state IN ('queued','running') LIMIT 1`;
        if (busyTask.length > 0)
            throw new MiraFailure(
                "CONFLICT",
                "Stop or finish the current task run before continuing."
            );
    }
    for (const id of input.attachmentIds) {
        const files = await query<
            { id: string }[]
        >`SELECT id FROM mira_attachments WHERE id = ${id} AND owner = ${context.owner} AND deleted_at IS NULL AND ready_at IS NOT NULL FOR SHARE`;
        if (!files[0])
            throw new MiraFailure("NOT_FOUND", "An attachment is no longer available.");
    }
    if (source.automationId) {
        const [automation] = await query<
            { settings: MiraChatSettings }[]
        >`SELECT settings FROM mira_automations WHERE id=${source.automationId} AND owner=${context.owner} AND deleted_at IS NULL FOR SHARE`;
        if (!automation) throw new MiraFailure("NOT_FOUND", "Automation not found.");
        conversation.settings = automation.settings;
        await query`UPDATE mira_conversations SET settings=${JSON.stringify(conversation.settings)}::text::jsonb WHERE id=${input.conversationId}`;
    }
    const manual = source.manual ?? !source.automationId;
    const settings = {
        ...conversation.settings,
        executionTarget: miraDefaultCodeTarget,
    };
    const defaultBudget = manual && !taskId && !source.automationId ? 0 : 300;
    const budgetSeconds = source.budgetSeconds ?? defaultBudget;
    if (!(await miraQueueAvailable(query, context.owner, manual)))
        throw new MiraFailure(
            "PRECONDITION_FAILED",
            "Mira's queue is full. Stop or finish queued work before adding more."
        );
    const id = Bun.randomUUIDv7(),
        userMessage = source.userMessageId ?? Bun.randomUUIDv7(),
        assistantMessage = Bun.randomUUIDv7();
    if (source.userMessageId) {
        const restored = await query<
            { id: string }[]
        >`UPDATE mira_messages SET state='completed' WHERE id=${userMessage} AND conversation_id=${input.conversationId} AND role='user' AND state='queued' AND content=${input.text} AND attachment_ids=${JSON.stringify(input.attachmentIds)}::text::jsonb RETURNING id`;
        if (restored.length === 0)
            throw new MiraFailure("CONFLICT", "The queued message changed.");
    } else
        await query`INSERT INTO mira_messages (id,conversation_id,role,content,state,attachment_ids) VALUES (${userMessage},${input.conversationId},'user',${input.text},'completed',${JSON.stringify(input.attachmentIds)}::text::jsonb)`;
    await query`INSERT INTO mira_messages (id,conversation_id,role,content,state,attachment_ids) VALUES (${assistantMessage},${input.conversationId},'assistant','','queued','[]'::jsonb)`;
    await query`INSERT INTO mira_runs (id, owner, request_key, request_hash, conversation_id, user_message_id, assistant_message_id, automation_id, automation_kind, task_id, state, priority, budget_seconds, manual, settings, source_computer, daytona_requested) VALUES (${id}, ${context.owner}, ${requestKey}, ${hash}, ${input.conversationId}, ${userMessage}, ${assistantMessage}, ${source.automationId ?? null}, (SELECT kind FROM mira_automations WHERE id=${source.automationId ?? null} AND owner=${context.owner}), ${taskId ?? null}, 'queued', ${manual ? 100 : 0}, ${budgetSeconds}, ${manual}, ${JSON.stringify(settings)}::text::jsonb, ${manual ? (input.sourceComputer ?? null) : null}, ${manual && !source.automationId && context.actor === `human:${context.owner}` && source.daytonaRequested === true})`;
    await query`UPDATE mira_conversations SET version = version + 1, updated_at = now() WHERE id = ${input.conversationId}`;
    await auditMira(query, context, "run.queued", id);
    return { id };
}

/**
 * Request cancellation without reporting an active provider turn as already stopped.
 * @param context - Authenticated product context.
 * @param id - Owned execution ID.
 * @returns Completion after the cancellation intent is durable.
 */
export async function cancelRun(context: MiraContext, id: string): Promise<void> {
    await miraTransaction(context, async (query) => {
        const [run] = await query<
            { state: string; assistantMessage: string }[]
        >`SELECT state, assistant_message_id AS "assistantMessage" FROM mira_runs WHERE id = ${id} AND owner = ${context.owner} FOR UPDATE`;
        if (!run) throw new MiraFailure("NOT_FOUND", "Run not found.");
        if (!["queued", "running"].includes(run.state)) return;
        await query`UPDATE mira_runs SET cancel_requested = true, state = CASE WHEN state = 'queued' THEN 'interrupted' ELSE state END, finished_at = CASE WHEN state = 'queued' THEN now() ELSE finished_at END WHERE id = ${id}`;
        if (run.state === "queued")
            await query`UPDATE mira_messages SET state = 'interrupted' WHERE id = ${run.assistantMessage}`;
        await auditMira(query, context, "run.cancel_requested", id);
    });
}

/**
 * Rename an owned conversation using the version last shown in the browser.
 * @param context - Authenticated product context.
 * @param input - Identity, expected version and validated title.
 * @returns Completion after the rename and audit commit.
 */
export async function renameConversation(
    context: MiraContext,
    input: { id: string; version: number; title: string }
): Promise<void> {
    await context.client.begin(async (query) => {
        const rows = await query<
            { id: string }[]
        >`UPDATE mira_conversations SET title = ${input.title}, version = version + 1, updated_at = now() WHERE id = ${input.id} AND owner = ${context.owner} AND version = ${input.version} AND deleted_at IS NULL RETURNING id`;
        if (!rows[0])
            throw new MiraFailure(
                "CONFLICT",
                "The conversation changed. Refresh before renaming."
            );
        await auditMira(query, context, "conversation.renamed", input.id);
    });
}

/**
 * Archive or remove chat content only after its active execution has stopped.
 * @param context - Authenticated product context.
 * @param input - Record, expected version and lifecycle action.
 * @returns Completion after the transition; provider cleanup is handled by the executor.
 */
export async function changeConversation(
    context: MiraContext,
    input: { id: string; version: number; action: "archive" | "restore" | "delete" }
): Promise<void> {
    await context.client.begin(async (query) => {
        await query`SELECT pg_advisory_xact_lock(hashtextextended(${`mira:controls:${context.owner}`},0))`;
        if (input.action === "delete") await lockMiraProposals(query, context.owner);
        const rows = await query<
            { id: string }[]
        >`SELECT id FROM mira_conversations WHERE id = ${input.id} AND owner = ${context.owner} AND version = ${input.version} AND deleted_at IS NULL FOR UPDATE`;
        if (!rows[0])
            throw new MiraFailure(
                "CONFLICT",
                "The conversation changed. Refresh before continuing."
            );
        const active = await query<
            { id: string }[]
        >`SELECT id FROM mira_runs WHERE conversation_id = ${input.id} AND state IN ('queued','running')`;
        const cloud = await query<
            { id: string }[]
        >`SELECT id FROM mira_daytona_jobs WHERE conversation_id=${input.id} AND owner=${context.owner} AND (state='queued' OR cleanup='pending') LIMIT 1`;
        const [code] = await query<
            { id: string }[]
        >`SELECT id FROM mira_code_publications WHERE owner=${context.owner} AND conversation_id=${input.id} AND state IN ('queued','publishing') LIMIT 1`;
        const [improvement] = await query<
            { id: string }[]
        >`SELECT id FROM mira_improvements WHERE owner=${context.owner} AND conversation_id=${input.id} AND state IN ('queued','checking','publishing','needs_attention') LIMIT 1`;
        if (improvement)
            throw new MiraFailure(
                "CONFLICT",
                "Finish or review automatic code work before changing this conversation."
            );
        if (code)
            throw new MiraFailure(
                "CONFLICT",
                "Cancel or finish code publication before changing this conversation."
            );
        if (cloud[0])
            throw new MiraFailure(
                "CONFLICT",
                "Cancel or finish the cloud jobs before changing this conversation."
            );
        if (active[0])
            throw new MiraFailure(
                "CONFLICT",
                "Stop the active run before changing the conversation."
            );
        if (input.action !== "restore")
            await query`UPDATE mira_runs SET approval_revoked_at=clock_timestamp() WHERE conversation_id=${input.id} AND owner=${context.owner} AND approval_revoked_at IS NULL`;
        if (input.action !== "restore") {
            await query`UPDATE mira_chat_inputs SET state='stopped',lease_token=NULL WHERE conversation_id=${input.id} AND owner=${context.owner} AND state IN ('pending','sending')`;
            await query`UPDATE mira_messages SET state='interrupted' WHERE conversation_id=${input.id} AND role='user' AND state='queued'`;
        }
        await query`UPDATE mira_conversations SET archived_at = ${input.action === "archive" ? new Date() : null}, deleted_at = ${input.action === "delete" ? new Date() : null}, title = CASE WHEN ${input.action === "delete"} THEN 'Deleted conversation' ELSE title END, version = version + 1, updated_at = now() WHERE id = ${input.id}`;
        if (input.action !== "restore") {
            await query`UPDATE mira_browser_access SET policy=NULL,state=CASE WHEN state='pending' THEN 'closed' ELSE 'stopping' END,
                closed_at=CASE WHEN state='pending' THEN clock_timestamp() ELSE NULL END
                WHERE owner=${context.owner} AND state IN ('pending','active')
                    AND conversation_id=${input.id}`;
            const browserAccess = await query<
                { id: string }[]
            >`SELECT id FROM mira_browser_access WHERE owner=${context.owner} AND conversation_id=${input.id}`;
            for (const access of browserAccess)
                await retireBrowserCommands(query, context.owner, access.id);
        }
        if (input.action === "delete") {
            await query`DELETE FROM mira_browser_workspaces WHERE conversation_id=${input.id}`;
            const computerAccess = await query<
                { id: string }[]
            >`SELECT id FROM mira_computer_access WHERE owner=${context.owner} AND run_id IN (SELECT id FROM mira_runs WHERE conversation_id=${input.id} AND owner=${context.owner})`;
            for (const access of computerAccess)
                await retireComputerCommands(query, context.owner, access.id);
            await query`UPDATE mira_improvements SET content='{}'::jsonb,content_hash='',message=NULL WHERE owner=${context.owner} AND conversation_id=${input.id}`;
            await query`UPDATE mira_code_publications SET content=jsonb_set(jsonb_set(content,'{title}','"chore: deleted proposal"'::jsonb),'{body}','"Conversation deleted."'::jsonb),content_hash='',message=NULL,inspection_requested=false,inspection_token=NULL,observation=NULL,state=CASE WHEN state='draft' THEN 'cancelled' ELSE state END,version=version+1,updated_at=now() WHERE owner=${context.owner} AND conversation_id=${input.id}`;
            await query`UPDATE mira_daytona_jobs SET content='{"title":"Deleted job","command":"true","inputs":[],"outputs":[]}'::jsonb,content_hash='',stdout='',stderr='',output='',files='[]'::jsonb,message=NULL,state=CASE WHEN state='draft' THEN 'cancelled' ELSE state END,version=version+1 WHERE owner=${context.owner} AND conversation_id=${input.id}`;
            await query`UPDATE mira_tool_receipts SET proposal=NULL,file_change=NULL,command_record=NULL,state=CASE WHEN state='awaiting_approval' THEN 'rejected' ELSE state END WHERE run_id IN (SELECT id FROM mira_runs WHERE conversation_id=${input.id} AND owner=${context.owner}) AND (proposal IS NOT NULL OR file_change IS NOT NULL OR command_record IS NOT NULL)`;
            await query`DELETE FROM mira_work_notes WHERE run_id IN (SELECT id FROM mira_runs WHERE conversation_id=${input.id} AND owner=${context.owner})`;
            await query`DELETE FROM mira_subagents WHERE run_id IN (SELECT id FROM mira_runs WHERE conversation_id=${input.id} AND owner=${context.owner})`;
            await query`UPDATE mira_messages SET content = '', parts='[]'::jsonb, attachment_ids = '[]'::jsonb WHERE conversation_id = ${input.id}`;
            await query`UPDATE mira_tasks SET conversation_id = NULL, version = version + 1, updated_at = now() WHERE conversation_id = ${input.id} AND owner = ${context.owner}`;
        }
        await auditMira(query, context, `conversation.${input.action}`, input.id);
    });
}
