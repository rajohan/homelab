import type { AvailableSourceUpdate } from "@homelab/contracts/sourceDependencies";

import { auditMira, type MiraContext, MiraFailure, type MiraQuery } from "./context";
import {
    buildDependencySnapshot,
    numericOrder,
    sourcePreparationKey,
    sourceTaskSelection,
} from "./sourceUpdates";
import { runMiraTask } from "./taskExecution";

/** Format the default title of a source preparation task.
 * @param rows - Nonempty reviewed selection.
 * @returns The title used when creating or revising a generated task.
 */
export function sourceTaskTitle(rows: readonly AvailableSourceUpdate[]) {
    return rows.length === 1
        ? `Prepare ${rows[0]!.name} ${rows[0]!.available} for review`
        : `Prepare ${rows.length} source dependency updates for review`;
}

/** Format the exact version pairs for review in the task and its history.
 * @param rows - Reviewed dependency versions in display order.
 * @returns One Markdown bullet per source.
 */
export function sourceTaskPins(rows: readonly AvailableSourceUpdate[]) {
    return rows
        .map((row) => `- ${row.name}: ${row.pinned} to ${row.available}`)
        .join("\n");
}

async function changedSelection(
    query: MiraQuery,
    owner: string,
    taskId: string,
    repository: string
) {
    const task = await sourceTaskSelection(query, owner, taskId, repository);
    if (
        !task.key ||
        task.reviewed.length === 0 ||
        task.status === "done" ||
        task.assignee !== "mira"
    )
        return null;
    const snapshot = await buildDependencySnapshot(query);
    if (!snapshot?.fresh) return null;
    const next: AvailableSourceUpdate[] = [];
    for (const previous of task.reviewed) {
        const row = snapshot.value.items.find((item) => item.id === previous.dependency);
        if (!row || row.status === "unknown") return null;
        if (row.status === "current" && numericOrder(row.pinned, previous.available) >= 0)
            continue;
        if (
            row.status !== "available" ||
            !row.available ||
            numericOrder(row.available, row.pinned) <= 0 ||
            numericOrder(row.available, previous.available) < 0
        )
            return null;
        next.push({
            dependency: row.id,
            name: row.name,
            pinned: row.pinned,
            available: row.available,
        });
    }
    const key = sourcePreparationKey(owner, repository, next);
    return next.length > 0 && key !== task.key ? { task, next, key } : null;
}

/** Show the exact previous and currently available targets for the same sources.
 * @param context - Operator who owns the task.
 * @param id - Existing task ID.
 * @param repository - Configured release repository.
 * @returns A version-bound offer for the chat and task card, or null when none is applicable.
 */
export async function readSourceTaskRefresh(
    context: MiraContext,
    id: string,
    repository: string
) {
    const offer = await changedSelection(context.client, context.owner, id, repository);
    if (!offer) return null;
    const { task, key, next } = offer;
    return {
        version: task.version,
        number: task.number,
        key,
        previous: task.reviewed,
        next,
    };
}

/** Accept one displayed selection and continue work in the original task conversation atomically.
 * @param context - Authenticated human with Updates and job permissions.
 * @param input - Task revision, exact displayed selection key and unique button press.
 * @param repository - Repository configured by the server.
 * @returns The existing conversation and its continued run, including on an identical retry.
 */
export async function acceptSourceTaskRefresh(
    context: MiraContext,
    input: { id: string; version: number; key: string; requestId: string },
    repository: string
) {
    if (context.run || context.actor !== `human:${context.owner}`)
        throw new MiraFailure(
            "FORBIDDEN",
            "Only the operator can approve new source versions."
        );
    return context.client.begin(async (query) => {
        const { id, version, key, requestId } = input;
        const scoped = { ...context, transaction: query };
        const start = () =>
            runMiraTask(
                scoped,
                {
                    id,
                    version: version + 1,
                    requestId,
                    reviewedRunId: null,
                    instructions:
                        "Continue with the updated source versions I approved in the task description.",
                },
                key
            );
        await query`SELECT pg_advisory_xact_lock(hashtextextended(${`mira:task:${context.owner}:${id}`},0))`;
        const [replay] = await query<
            { id: string }[]
        >`SELECT id FROM mira_runs WHERE request_key=${context.owner + ":" + requestId}`;
        if (replay) return start();
        const offer = await changedSelection(query, context.owner, id, repository);
        if (!offer || offer.key !== key || offer.task.version !== version)
            throw new MiraFailure(
                "CONFLICT",
                "The task or available versions changed. Review the new selection."
            );
        const { task, next } = offer;
        await query`SELECT pg_advisory_xact_lock(hashtextextended(${`mira:task:${context.owner}:${key}`},0))`;
        const [duplicate] = await query<
            { number: number }[]
        >`SELECT task_number AS number FROM mira_tasks WHERE owner=${context.owner} AND id<>${id} AND (preparation_key=${key} OR (preparation_key IS NULL AND id=${key})) AND deleted_at IS NULL`;
        if (duplicate)
            throw new MiraFailure(
                "CONFLICT",
                `Task #${duplicate.number} already has these exact versions. Continue in that task.`
            );
        // Chat completion locks the conversation before the task. Keep that order on resume.
        await query`SELECT id FROM mira_conversations WHERE owner=${context.owner} AND id=(SELECT conversation_id FROM mira_tasks WHERE id=${id} AND owner=${context.owner}) FOR UPDATE`;
        const pins = sourceTaskPins(next);
        const previous = sourceTaskPins(task.reviewed);
        const description = task.description.includes(previous)
            ? task.description.replace(previous, pins)
            : task.description + "\n\nApproved source updates:\n" + pins;
        if (description.length > 32_000)
            throw new MiraFailure(
                "CONFLICT",
                "Shorten the task description before adding the updated versions."
            );
        const title =
            task.title === sourceTaskTitle(task.reviewed)
                ? sourceTaskTitle(next)
                : task.title;
        const rows = await query<
            { id: string }[]
        >`UPDATE mira_tasks SET preparation_key=${key},preparation_updates=${JSON.stringify(next)}::text::jsonb,title=${title},description=${description},status=CASE WHEN status='blocked' THEN 'todo' ELSE status END,version=version+1,updated_at=now() WHERE id=${id} AND owner=${context.owner} AND version=${version} AND deleted_at IS NULL RETURNING id`;
        if (rows.length !== 1)
            throw new MiraFailure("CONFLICT", "The task changed. Review it again.");
        await query`INSERT INTO mira_progress(id,task_id,actor,content) VALUES(${Bun.randomUUIDv7()},${id},${context.actor},${"Approved updated source versions:\n" + pins})`;
        await auditMira(query, context, "task.source_versions_approved", id);
        return start();
    });
}
