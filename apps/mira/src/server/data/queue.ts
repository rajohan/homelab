import type {
    MiraActivity,
    MiraMessagePart,
    MiraRunSummary,
    MiraSchedule,
} from "@homelab/contracts/mira";
import type { SQL, TransactionSQL } from "bun";

import {
    miraDependenciesAllowed,
    miraRunAllowed,
    nextMiraOccurrence,
    resumeMiraControls,
} from "./automations";
import { lockBrowserOwner, retainChatBrowser } from "./browserAccess";
import { pendingCalendarReminders, scheduleCalendarReminders } from "./calendarReminders";
import {
    miraGeneralManualRunLimit,
    miraQueueAvailable,
    miraRunConcurrencyPerLane,
} from "./capacity";
import { auditMira, type MiraContext, type MiraQuery } from "./context";
import { enqueueTurn } from "./conversations";
import { scheduleMiraEvents } from "./events";
import { miraObservationFingerprint, notifyMiraRun } from "./notifications";
import { currentTaskChange, pendingTaskChanges } from "./taskChanges";
import {
    latestTaskEdit,
    pendingTaskContinuations,
    scheduleTaskContinuations,
    taskContinuationAllowed,
} from "./taskSteering";

export interface MiraRunCatalog {
    models: string[];
    defaultModel: string | null;
}

export interface MiraClaim {
    id: string;
    owner: string;
    conversationId: string;
    userMessageId: string;
    assistantMessageId: string;
    automationId: string | null;
    automationKind?: string | null;
    taskId: string | null;
    leaseToken: string;
    /** Zero means direct Chat runs until completion or explicit cancellation. */
    budgetSeconds: number;
    manual: boolean;
    deadlineAt?: number | null;
    taskAssessment?: boolean;
    taskResumed?: boolean;
    calendarEventId?: string | null;
}

/**
 * Reconcile lost run ownership without requiring an authenticated inference provider.
 * @param client - Executor database pool; no new work is claimed by this operation.
 * @returns The number of expired runs whose outcomes now require review.
 */
export async function reconcileMiraRuns(client: SQL): Promise<number> {
    return client.begin(async (query) => {
        await query`SELECT pg_advisory_xact_lock(hashtextextended('homelab:mira:claim', 0))`;
        return reconcileExpired(query);
    });
}

async function finishInterruptedToolReceipts(query: TransactionSQL, runId: string) {
    // The two observation names preserve the classification of pre-migration receipts.
    await query`UPDATE mira_tool_receipts SET state='failed',message='The read did not complete.',finished_at=now()
        WHERE run_id=${runId} AND state='running' AND (read_only OR tool IN ('mira_computer_observe','mira_browser_observe'))`;
    await query`UPDATE mira_tool_receipts SET state='unknown',message='The tool receipt was not completed. Review before continuing.',finished_at=now()
        WHERE run_id=${runId} AND state='running'`;
}

async function reconcileExpired(query: TransactionSQL): Promise<number> {
    const expired = await query<
        { id: string; assistantMessageId: string; owner: string }[]
    >`UPDATE mira_runs SET state = 'needs_attention', message = 'The executor disconnected. Review this run before continuing; actions were not replayed.', finished_at = now() WHERE state = 'running' AND lease_expires_at < now() RETURNING id, owner, assistant_message_id AS "assistantMessageId"`;
    for (const run of expired) {
        await notifyMiraRun(query, run.id);
        await query`UPDATE mira_messages SET state = 'failed' WHERE id = ${run.assistantMessageId}`;
        await finishInterruptedToolReceipts(query, run.id);
        await auditMira(
            query,
            { owner: run.owner, actor: "mira:executor" },
            "run.needs_attention",
            run.id
        );
    }
    return expired.length;
}

/**
 * Claim independent runs while preserving priority for user-started conversations.
 * @param client - Mira's bounded database pool, separate from infrastructure workers.
 * @param workerId - Current executor process identity.
 * @param lane - Foreground capacity never runs scheduled work.
 * @param catalog - Current executor model catalog; unavailable choices remain queued.
 * @returns One leased run, or null when this dispatcher has no eligible work.
 */
export async function claimMiraRun(
    client: SQL,
    workerId: string,
    lane: "foreground" | "general",
    catalog?: MiraRunCatalog
): Promise<MiraClaim | null> {
    return client.begin(async (query) => {
        await query`SELECT pg_advisory_xact_lock(hashtextextended('homelab:mira:claim', 0))`;
        await reconcileExpired(query);
        const [active] = await query<
            { total: number; manual: number }[]
        >`SELECT count(*)::int AS total,count(*) FILTER (WHERE manual AND NOT task_resumed)::int AS manual FROM mira_runs WHERE state='running' AND lane=${lane}`;
        if (!active || active.total >= miraRunConcurrencyPerLane) return null;
        const includeManual =
            lane !== "general" || active.manual < miraGeneralManualRunLimit;
        // Bound skipped entries so deliberately disabled jobs cannot monopolize a claim.
        for (let skipped = 0; skipped < 20; skipped++) {
            const [run] = await query<
                Omit<MiraClaim, "leaseToken">[]
            >`SELECT id,owner,conversation_id AS "conversationId", user_message_id AS "userMessageId", assistant_message_id AS "assistantMessageId", automation_id AS "automationId", automation_kind AS "automationKind", task_id AS "taskId", budget_seconds AS "budgetSeconds", manual, task_resumed AS "taskResumed",
                (SELECT id FROM mira_calendar_events e WHERE e.mira_reminder_run_id=mira_runs.id AND e.owner=mira_runs.owner) AS "calendarEventId"
                FROM mira_runs WHERE state = 'queued' AND NOT cancel_requested AND (${includeManual} OR NOT manual OR task_resumed) AND (${lane === "general"} OR (manual AND NOT task_resumed))
                AND ((manual AND NOT task_resumed) OR NOT EXISTS (SELECT 1 FROM mira_switches WHERE owner=mira_runs.owner AND key='autonomy' AND NOT enabled))
                AND (${catalog === undefined} OR COALESCE(settings->>'model',${catalog?.defaultModel ?? null}) IN (SELECT jsonb_array_elements_text(${JSON.stringify(catalog?.models ?? [])}::text::jsonb))) ORDER BY priority DESC, id LIMIT 1 FOR UPDATE SKIP LOCKED`;
            if (!run) return null;
            // A pause/delete may hold controls while waiting for this row. Never wait in reverse order.
            const [controls] = await query<
                { acquired: boolean }[]
            >`SELECT pg_try_advisory_xact_lock(hashtextextended(${`mira:controls:${run.owner}`},0)) AS acquired`;
            if (!controls?.acquired) return null;
            // A pause racing selection defers this same request; it must not consume it.
            if (
                (run.taskResumed || run.calendarEventId) &&
                !(await taskContinuationAllowed(query, run.owner))
            )
                return null;
            if (run.calendarEventId) {
                const [current] = await query<
                    { id: string }[]
                >`SELECT id FROM mira_calendar_events WHERE id=${run.calendarEventId} AND owner=${run.owner} AND mira_reminder_run_id=${run.id} AND mira_reminder_until>now()`;
                if (!current) {
                    await query`UPDATE mira_runs SET state='interrupted',message='The calendar reminder expired before execution.',finished_at=now() WHERE id=${run.id}`;
                    await query`UPDATE mira_messages SET state='interrupted' WHERE id=${run.assistantMessageId}`;
                    continue;
                }
            }
            if (
                !(run.manual
                    ? await miraDependenciesAllowed(query, run.owner, run.automationId)
                    : await miraRunAllowed(query, run.owner, run.automationId))
            ) {
                await query`UPDATE mira_runs SET state = 'interrupted', message = 'Automation disabled before execution.', finished_at = now() WHERE id = ${run.id}`;
                await query`UPDATE mira_messages SET state = 'interrupted' WHERE id = ${run.assistantMessageId}`;
                continue;
            }
            if (run.taskId && run.manual) {
                const [task] = await query<{ id: string }[]>`
                    SELECT t.id FROM mira_tasks t JOIN mira_runs r ON r.id=${run.id} AND r.owner=t.owner
                    WHERE t.id=${run.taskId} AND t.owner=${run.owner} AND t.deleted_at IS NULL
                        AND t.assignee='mira' AND t.status NOT IN ('blocked','done')
                        AND (t.work_stopped_at IS NULL OR t.work_stopped_at<r.created_at)
                        AND (NOT r.task_auto_started OR (t.auto_start AND (t.auto_start_revoked_at IS NULL OR t.auto_start_revoked_at<r.created_at))) FOR UPDATE OF t`;
                if (!task) {
                    await query`UPDATE mira_runs SET state='interrupted',cancel_requested=true,message='Task work was paused or stopped before execution.',finished_at=now() WHERE id=${run.id}`;
                    await query`UPDATE mira_messages SET state='interrupted' WHERE id=${run.assistantMessageId}`;
                    continue;
                }
                const started = await query<{ id: string }[]>`
                    UPDATE mira_tasks SET status='in_progress',version=version+1,updated_at=clock_timestamp()
                    WHERE id=${run.taskId} AND owner=${run.owner} AND status='todo' RETURNING id`;
                if (started.length > 0)
                    await auditMira(
                        query,
                        { owner: run.owner, actor: `mira:${run.id}` },
                        "task.started",
                        run.taskId
                    );
                await query`UPDATE mira_runs SET task_change_id=${await latestTaskEdit(query, run.owner, run.taskId)} WHERE id=${run.id}`;
            }
            if (run.taskId && !run.manual) {
                const [change] = await query<{ eventId: string }[]>`
                    SELECT e.id AS "eventId" FROM mira_event_deliveries d JOIN mira_events e ON e.id=d.event_id
                    WHERE d.run_id=${run.id} AND e.owner=${run.owner} AND e.task_id=${run.taskId} AND e.kind='task_changed'`;
                run.taskAssessment = Boolean(change);
                await query`SELECT id FROM mira_tasks WHERE id=${run.taskId} AND owner=${run.owner} FOR SHARE`;
                const [due] = await query<
                    { valid: boolean }[]
                >`SELECT EXISTS (SELECT 1 FROM mira_event_deliveries d JOIN mira_events e ON e.id=d.event_id JOIN mira_tasks t ON t.id=e.task_id AND t.owner=e.owner WHERE d.run_id=${run.id} AND e.kind='task_due' AND t.id=${run.taskId} AND t.owner=${run.owner} AND t.deleted_at IS NULL AND t.status<>'done' AND t.due_at<=now() AND e.source_key=t.id::text || ':' || t.due_at::text) AS valid`;
                const valid = change
                    ? await currentTaskChange(
                          query,
                          run.owner,
                          run.taskId,
                          change.eventId
                      )
                    : due?.valid;
                if (!valid) {
                    await query`UPDATE mira_runs SET state='interrupted', message=${change ? "Task changed before assessment started." : "Task deadline changed before execution."}, finished_at=now() WHERE id=${run.id}`;
                    await query`UPDATE mira_messages SET state='interrupted' WHERE id=${run.assistantMessageId}`;
                    continue;
                }
            }
            // Completion must not consume changes that occurred after this run began.
            const observationHash = run.automationId
                ? await miraObservationFingerprint(query, run.owner, run.id)
                : null;
            const deadlineAt =
                run.budgetSeconds === 0 ? null : Date.now() + run.budgetSeconds * 1000;
            const leaseToken = crypto.randomUUID();
            // Freeze the automatic model in the same transaction as the claim.
            // The executor must not reinterpret null using a different global default.
            if (catalog) {
                const automatic = catalog.defaultModel;
                await query`UPDATE mira_runs SET settings=jsonb_set(settings,'{model}',to_jsonb(COALESCE(settings->>'model',${automatic}::text))) WHERE id=${run.id}`;
            }
            await query`UPDATE mira_runs SET state = 'running', message = NULL, worker_id = ${workerId}, lease_token = ${leaseToken}, lease_expires_at = clock_timestamp() + interval '30 seconds', lane = ${lane}, started_at = clock_timestamp(), observation_hash = ${observationHash} WHERE id = ${run.id}`;
            await query`UPDATE mira_messages SET state = 'streaming' WHERE id = ${run.assistantMessageId}`;
            await auditMira(
                query,
                { owner: run.owner, actor: `mira:${run.id}` },
                "run.started",
                run.id
            );
            return {
                ...run,
                leaseToken,
                deadlineAt,
            };
        }
        return null;
    });
}

/**
 * Renew authority only for the current lease and recheck explicit cancellation.
 * @param client - Executor database pool.
 * @param run - Claimed run and opaque fencing token.
 * @returns Whether the active provider work may continue.
 */
export async function renewMiraRun(client: SQL, run: MiraClaim): Promise<boolean> {
    const rows = await client<
        { cancelRequested: boolean }[]
    >`UPDATE mira_runs SET cancel_requested=cancel_requested OR (${Boolean(run.manual && run.taskId)} AND EXISTS (SELECT 1 FROM mira_tasks t WHERE t.id=mira_runs.task_id AND t.owner=mira_runs.owner AND (t.deleted_at IS NOT NULL OR t.work_stopped_at>=mira_runs.created_at))), lease_expires_at = now() + interval '30 seconds' WHERE id = ${run.id} AND state = 'running' AND lease_token = ${run.leaseToken} AND lease_expires_at > now() RETURNING cancel_requested AS "cancelRequested"`;
    return rows[0]?.cancelRequested === false;
}

/**
 * Persist streaming text only while this executor still owns the active run.
 * @param client - Executor database pool.
 * @param run - Current lease.
 * @param content - Bounded accumulated assistant text.
 * @param parts - Stable reply boundaries within the accumulated text.
 * @returns Whether this fenced write was accepted.
 */
export async function saveMiraDelta(
    client: SQL,
    run: MiraClaim,
    content: string,
    parts: MiraMessagePart[] = []
): Promise<boolean> {
    const rows = await client<
        { id: string }[]
    >`UPDATE mira_messages SET content = ${content}, parts=${JSON.stringify(parts)}::text::jsonb WHERE id = ${run.assistantMessageId} AND EXISTS (SELECT 1 FROM mira_runs WHERE id = ${run.id} AND state = 'running' AND lease_token = ${run.leaseToken} AND lease_expires_at > now()) RETURNING id`;
    return rows.length === 1;
}

/**
 * Finish a leased run without overwriting the result of lease-loss reconciliation.
 * @param client - Executor database pool.
 * @param run - Current fencing token and message identity.
 * @param outcome - Observed terminal provider result or explicitly uncertain failure.
 * @returns Whether this worker still owned the run at completion.
 */
export async function finishMiraRun(
    client: SQL,
    run: MiraClaim,
    outcome: {
        state: "completed" | "interrupted" | "failed" | "needs_attention";
        text: string;
        parts?: MiraMessagePart[];
        message: string | null;
        providerTurn?: string;
    }
): Promise<boolean> {
    return client.begin(async (query) => {
        // Match message admission's conversation -> task -> run lock order.
        const directChat = run.manual && !run.taskId && !run.automationId;
        if (directChat) await lockBrowserOwner(query, run.owner);
        await query`SELECT id FROM mira_conversations WHERE id=${run.conversationId} AND owner=${run.owner} FOR UPDATE`;
        if (run.manual && run.taskId) {
            // Match task edits' conversation -> task -> run order. The shared task
            // lock makes the terminal clock boundary follow all committed edits.
            await query`SELECT id FROM mira_tasks WHERE id=${run.taskId} AND owner=${run.owner} FOR SHARE`;
        }
        const [owned] = await query<
            { id: string; cancelRequested: boolean }[]
        >`SELECT id,cancel_requested AS "cancelRequested" FROM mira_runs WHERE id=${run.id} AND state='running' AND lease_token=${run.leaseToken} AND lease_expires_at>clock_timestamp() FOR UPDATE`;
        if (!owned) return false;
        await finishInterruptedToolReceipts(query, run.id);
        const [receipts] = await query<
            { uncertain: boolean }[]
        >`SELECT EXISTS(SELECT 1 FROM mira_tool_receipts WHERE run_id=${run.id} AND state='unknown') AS uncertain`;
        const observed =
            outcome.state === "interrupted" && !owned.cancelRequested
                ? {
                      ...outcome,
                      state: "needs_attention" as const,
                      message:
                          "Mira was interrupted before completing this run. Review its progress before continuing; actions were not replayed.",
                  }
                : outcome;
        const terminal = receipts?.uncertain
            ? {
                  ...observed,
                  state: "needs_attention" as const,
                  message: "An action outcome needs review before continuing.",
              }
            : observed;

        if (directChat && terminal.state === "completed" && !owned.cancelRequested)
            await retainChatBrowser(query, run.owner, {
                id: run.id,
                leaseToken: run.leaseToken,
            });
        const rows = await query<
            { id: string }[]
        >`UPDATE mira_runs SET state = ${terminal.state}, message = ${terminal.message}, provider_turn = COALESCE(${terminal.providerTurn ?? null}, provider_turn), finished_at = clock_timestamp(), lease_expires_at = NULL WHERE id = ${run.id} AND state = 'running' AND lease_token = ${run.leaseToken} AND lease_expires_at > now() RETURNING id`;
        if (!rows[0]) return false;
        await query`UPDATE mira_messages SET content = ${terminal.text}, parts=${JSON.stringify(terminal.parts ?? [])}::text::jsonb, state = ${terminal.state === "needs_attention" ? "failed" : terminal.state} WHERE id = ${run.assistantMessageId}`;
        await query`UPDATE mira_conversations SET updated_at = now() WHERE id = ${run.conversationId}`;
        await notifyMiraRun(query, run.id);
        await auditMira(
            query,
            { owner: run.owner, actor: `mira:${run.id}` },
            `run.${terminal.state}`,
            run.id
        );
        return true;
    });
}

async function lockScheduledOwners(
    query: TransactionSQL,
    now: Date,
    calendar: readonly { owner: string }[],
    catalog?: MiraRunCatalog
): Promise<string[]> {
    // Snapshot bounded candidate owners before taking any task, automation or delivery locks.
    // New owners discovered on a later tick must not introduce control locks after row locks.
    const rows = await query<{ owner: string }[]>`
        SELECT owner FROM (SELECT owner FROM mira_automations WHERE deleted_at IS NULL AND next_run_at<=${now} AND (${catalog === undefined} OR COALESCE(settings->>'model',${catalog?.defaultModel ?? null}) IN (SELECT jsonb_array_elements_text(${JSON.stringify(catalog?.models ?? [])}::text::jsonb))) ORDER BY next_run_at LIMIT 20) recurring
        UNION SELECT owner FROM (SELECT t.owner FROM mira_tasks t WHERE t.deleted_at IS NULL AND t.status<>'done' AND t.due_at<=${now} AND t.due_at>${new Date(now.getTime() - 86_400_000)} AND NOT EXISTS (SELECT 1 FROM mira_events e WHERE e.owner=t.owner AND e.kind='task_due' AND e.source_key=t.id::text || ':' || t.due_at::text) ORDER BY t.due_at LIMIT 20) tasks
        UNION SELECT owner FROM (SELECT e.owner FROM mira_event_deliveries d JOIN mira_events e ON e.id=d.event_id JOIN mira_automations a ON a.id=d.automation_id AND a.owner=e.owner WHERE d.state='pending' AND d.next_attempt_at<=${now} AND (${catalog === undefined} OR COALESCE(a.settings->>'model',${catalog?.defaultModel ?? null}) IN (SELECT jsonb_array_elements_text(${JSON.stringify(catalog?.models ?? [])}::text::jsonb))) ORDER BY d.next_attempt_at,e.id LIMIT 20) deliveries
        ORDER BY owner`;
    const changes = await pendingTaskChanges(query, now);
    const continuations = await pendingTaskContinuations(query, now);
    const owners = [
        ...new Set(
            [...rows, ...changes, ...continuations, ...calendar].map((row) => row.owner)
        ),
    ].toSorted();
    for (const owner of owners)
        await query`SELECT pg_advisory_xact_lock(hashtextextended(${`mira:controls:${owner}`},0))`;
    return owners;
}

/**
 * Dispatch due recurring work once, with durable scheduling and no missed-run burst.
 * @param client - Dedicated agent executor database pool.
 * @param now - Clock supplied for deterministic scheduling tests.
 * @param catalog - Current provider availability; unavailable selections wait without advancing their schedule.
 * @returns Number of newly queued runs.
 */
export async function scheduleMiraRuns(
    client: SQL,
    now = new Date(),
    catalog?: MiraRunCatalog
): Promise<number> {
    return client.begin(async (query) => {
        await query`SELECT pg_advisory_xact_lock(hashtextextended('homelab:mira:scheduler', 0))`;
        await resumeMiraControls(query, now);
        const calendar =
            !catalog ||
            (catalog.defaultModel && catalog.models.includes(catalog.defaultModel))
                ? await pendingCalendarReminders(query, now)
                : [];
        const owners = await lockScheduledOwners(query, now, calendar, catalog);
        const due = await query<
            {
                id: string;
                owner: string;
                title: string;
                prompt: string;
                schedule: MiraSchedule;
                budgetSeconds: number;
                nextRunAt: Date;
            }[]
        >`SELECT id, owner, title, prompt, schedule, budget_seconds AS "budgetSeconds", next_run_at AS "nextRunAt" FROM mira_automations WHERE owner IN (SELECT jsonb_array_elements_text(${JSON.stringify(owners)}::text::jsonb)) AND deleted_at IS NULL AND next_run_at <= ${now} AND (${catalog === undefined} OR COALESCE(settings->>'model',${catalog?.defaultModel ?? null}) IN (SELECT jsonb_array_elements_text(${JSON.stringify(catalog?.models ?? [])}::text::jsonb))) ORDER BY next_run_at LIMIT 20 FOR UPDATE SKIP LOCKED`;
        let queued = await scheduleTaskContinuations(query, now, owners);
        queued += await scheduleMiraEvents(query, now, owners, catalog);
        queued += await scheduleCalendarReminders(query, now, calendar);
        for (const automation of due) {
            const next = nextMiraOccurrence(
                automation.schedule,
                now.getTime(),
                new Date(automation.nextRunAt).getTime()
            );
            const allowed = await miraRunAllowed(query, automation.owner, automation.id);
            if (automation.schedule.kind !== "once" || !allowed)
                await query`UPDATE mira_automations SET next_run_at = ${next} WHERE id = ${automation.id}`;
            if (!allowed) continue;
            const active = await query<
                { id: string }[]
            >`SELECT id FROM mira_runs WHERE automation_id = ${automation.id} AND state IN ('queued','running')`;
            if (active[0]) continue;
            if (!(await miraQueueAvailable(query, automation.owner, false))) continue;
            const id = Bun.randomUUIDv7();
            await query`INSERT INTO mira_conversations (id, owner, title) VALUES (${id}, ${automation.owner}, ${automation.title})`;
            await enqueueTurn(
                query,
                { owner: automation.owner, actor: "mira:scheduler" },
                {
                    conversationId: id,
                    requestId: Bun.randomUUIDv7(),
                    text: automation.prompt,
                    attachmentIds: [],
                },
                { automationId: automation.id, budgetSeconds: automation.budgetSeconds }
            );
            if (automation.schedule.kind === "once")
                await query`UPDATE mira_automations SET next_run_at = NULL WHERE id = ${automation.id}`;
            queued++;
        }
        return queued;
    });
}

/**
 * Read paginated agent executions independently of infrastructure worker capacity.
 * @param context - Authenticated product context.
 * @param before - Optional UUID cursor.
 * @param taskId - Optional owned task filter.
 * @returns Public execution outcomes and pagination metadata.
 */
export async function listMiraRuns(
    context: MiraContext,
    before?: string,
    taskId?: string
) {
    const rows = await context.client<
        MiraRunSummary[]
    >`SELECT r.followup_resolution AS "followupResolution",r.id, r.conversation_id AS "conversationId", r.automation_id AS "automationId", r.task_id AS "taskId", r.state, r.cancel_requested AS "cancelRequested", r.message, r.created_at::text AS "createdAt", r.started_at::text AS "startedAt", r.finished_at::text AS "finishedAt", COALESCE(c.title, 'Deleted conversation') AS title, a.title AS "automationName", c.id IS NOT NULL AS "conversationAvailable" FROM mira_runs r LEFT JOIN mira_conversations c ON c.id = r.conversation_id AND c.owner = r.owner AND c.deleted_at IS NULL LEFT JOIN mira_automations a ON a.id = r.automation_id AND a.owner = r.owner AND a.deleted_at IS NULL WHERE r.owner = ${context.owner} AND (${taskId ?? null}::uuid IS NULL OR r.task_id = ${taskId ?? null}::uuid) AND (${before ?? null}::uuid IS NULL OR r.id < ${before ?? null}::uuid) ORDER BY r.id DESC LIMIT 30`;
    return { rows, nextCursor: rows.length === 30 ? rows.at(-1)!.id : null };
}

/**
 * Persist runtime activity and bounded provider display summaries, never raw hidden reasoning or tool payloads.
 * @param client - Executor-owned database pool.
 * @param run - Current fenced lease.
 * @param activity - Observed provider stage or host-tool execution.
 * @param completed - Summary sections the provider finished since the last write, in order.
 * @returns Whether the current run accepted the update.
 */
export async function saveMiraActivity(
    client: SQL,
    run: MiraClaim,
    activity: MiraActivity,
    completed: readonly MiraActivity[] = []
): Promise<boolean> {
    const write = async (query: MiraQuery, section: MiraActivity) => {
        const rows = await query<
            { id: string }[]
        >`UPDATE mira_runs SET activity = ${JSON.stringify(section)}::text::jsonb WHERE id = ${run.id} AND state = 'running' AND NOT cancel_requested AND lease_token = ${run.leaseToken} AND lease_expires_at > now() RETURNING id`;
        return rows.length === 1;
    };
    if (completed.length === 0) return write(client, activity);
    // Each UPDATE fires mira_work_note_changed, journaling sections in their arrival order.
    return client.begin(async (query) => {
        for (const section of completed) {
            if (!(await write(query, section))) return false;
        }
        return write(query, activity);
    });
}

/** Return a claimed message to its existing queue entry before submitting anything to the provider.
 * @param client - Executor database.
 * @param run - Current fenced lease, with no provider turn or tool receipts.
 * @param message - Safe actionable explanation.
 * @returns Whether the unstarted message was preserved for automatic dispatch after reconnecting.
 */
export async function deferMiraRun(
    client: SQL,
    run: MiraClaim,
    message: string
): Promise<boolean> {
    return client.begin(async (query) => {
        const rows = await query<
            { id: string }[]
        >`UPDATE mira_runs SET state='queued',message=${message},worker_id=NULL,lease_token=NULL,lease_expires_at=NULL,started_at=NULL,lane=NULL WHERE id=${run.id} AND state='running' AND NOT cancel_requested AND lease_token=${run.leaseToken} AND lease_expires_at>clock_timestamp() AND provider_turn IS NULL AND NOT EXISTS(SELECT 1 FROM mira_tool_receipts WHERE run_id=${run.id}) RETURNING id`;
        if (!rows[0]) return false;
        await query`UPDATE mira_messages SET state='queued' WHERE id=${run.assistantMessageId}`;
        return true;
    });
}
