import type { Capability } from "@homelab/contracts/operations";
import {
    updateBatchRequestSchema,
    updateBatchScopeSchema,
    updateListSchema,
    updatePolicyGroupSchema,
    updatePolicySchema,
    updateReportSchema,
    updateRequestSchema,
} from "@homelab/contracts/updates";
import * as v from "valibot";

import { runOperation, trpc } from "../../api/trpc";
import { requireCapability } from "../../automation/authentication";
import { enqueueJob, lockQueue } from "../../jobs/queue";
import { manualApprovalMessage } from "../../jobs/types";
import { authorizedOperations } from "../../operations/authorization";
import type { OperationsContext } from "../../operations/context";
import { OperationFailure } from "../../operations/errors";
import { sortedInventory } from "../../operations/sortedInventory";
import { requestUpdate } from "./actions";
import { readUpdateBatchPlan, requestUpdateBatch } from "./batch";
import { readUpdateReport, readUpdateSources, staleUpdateReport } from "./inventory";
import { queueUpdateCheck } from "./job";
import {
    readUpdatePolicies,
    writeUpdatePolicy,
    writeUpdatePolicyGroup,
} from "./policies";
import { recordRestartObservation } from "./restartObservation";
import { automaticUpdateKeys, matchesUpdateTarget, updateControl } from "./selection";

async function verifyOperator(context: OperationsContext, capability: Capability) {
    const { principal } = authorizedOperations(context, capability);
    if (principal.kind !== "human" || !context.verifyHuman)
        throw new OperationFailure(
            "FORBIDDEN",
            "A recently verified operator is required."
        );
    const current = await context.verifyHuman();
    if (current.kind !== "human" || current.id !== principal.id)
        throw new OperationFailure("UNAUTHORIZED", "The signed-in account changed.");
    requireCapability(current, capability);
}

export const updatesRouter = trpc.router({
    check: trpc.procedure
        .input(v.pick(updateRequestSchema, ["requestId"]))
        .mutation(({ ctx, input }) =>
            runOperation(async () => {
                const { operations, principal } = authorizedOperations(
                    ctx,
                    "updates:refresh"
                );
                requireCapability(principal, "jobs:run");
                const handler = operations.registry.get("updates.releases");
                const sources = operations.updateSources ?? [];
                if (!handler || sources.length === 0)
                    throw new OperationFailure(
                        "PRECONDITION_FAILED",
                        "No update sources are configured."
                    );
                const actor = `${principal.kind}:${principal.id}`;
                const key = `${actor}:check-updates:${input.requestId}`;
                return operations.client.begin(async (transaction) => {
                    await lockQueue(transaction);
                    const [existing] = await transaction<{ id: string }[]>`
                        SELECT id FROM job_runs WHERE action = 'updates.releases'
                        AND (idempotency_key = ${key} OR (state IN ('queued', 'running')
                          AND NOT cancel_requested AND payload->>'source' IS NULL
                          AND payload->>'purpose' IS NULL))
                        ORDER BY (idempotency_key = ${key}) DESC, created_at DESC LIMIT 1`;
                    if (existing) return { id: existing.id };
                    const [report] = await transaction<{ key: string }[]>`
                        SELECT key FROM operation_snapshots
                        WHERE key = ANY(${transaction.array(
                            sources.map((source) => `updates:${source.id}`),
                            "TEXT"
                        )})
                        AND captured_at > now() - interval '26 hours' LIMIT 1`;
                    if (!report && sources.every((source) => source.publisher !== null))
                        throw new OperationFailure(
                            "PRECONDITION_FAILED",
                            "No source has published inventory in the last 26 hours. Refresh a host publisher before checking versions."
                        );
                    return {
                        id: await enqueueJob(transaction, handler.definition, actor, key),
                    };
                });
            })
        ),
    prepare: trpc.procedure
        .input(
            v.strictObject({
                requestId: updateRequestSchema.entries.requestId,
                source: updateBatchScopeSchema.entries.source,
                target: v.optional(updateRequestSchema.entries.target),
            })
        )
        .mutation(({ ctx, input }) =>
            runOperation(async () => {
                const { operations, principal } = authorizedOperations(
                    ctx,
                    ctx.principal?.capabilities.includes("updates:apply")
                        ? "updates:apply"
                        : "updates:refresh"
                );
                requireCapability(principal, "jobs:run");
                const target = input.target
                    ? operations.updateTargets?.find((entry) => entry.id === input.target)
                    : undefined;
                if (input.target && !target)
                    throw new OperationFailure(
                        "NOT_FOUND",
                        "This update target is not configured."
                    );
                const source = target?.source ?? input.source;
                if (
                    (target && input.source && target.source !== input.source) ||
                    (source &&
                        !operations.updateSources?.some((entry) => entry.id === source))
                )
                    throw new OperationFailure(
                        "NOT_FOUND",
                        "This update source is not configured."
                    );
                const handler = operations.registry.get("updates.releases");
                if (!handler)
                    throw new OperationFailure(
                        "PRECONDITION_FAILED",
                        "Update checks are not configured."
                    );
                return operations.client.begin(async (transaction) => {
                    await lockQueue(transaction);
                    return {
                        id: await enqueueJob(
                            transaction,
                            handler.definition,
                            `${principal.kind}:${principal.id}`,
                            `${principal.kind}:${principal.id}:prepare-update:${input.requestId}`,
                            { ...(source ? { source } : {}), purpose: "prepare" }
                        ),
                    };
                });
            })
        ),
    plan: trpc.procedure
        .input(v.pick(updateRequestSchema, ["target", "item"]))
        .query(({ ctx, input }) =>
            runOperation(async () => {
                const { operations } = authorizedOperations(ctx, "updates:read");
                const target = operations.updateTargets?.find(
                    (entry) => entry.id === input.target
                );
                if (!target)
                    throw new OperationFailure(
                        "NOT_FOUND",
                        "This update target is not configured."
                    );
                const report = await readUpdateReport(operations.client, target.source);
                const item = report?.items.find((entry) => entry.id === input.item);
                if (!report || !item)
                    throw new OperationFailure(
                        "NOT_FOUND",
                        "This software observation is no longer available."
                    );
                return { item, control: updateControl(target, report, item) };
            })
        ),
    batchPlan: trpc.procedure.input(updateBatchScopeSchema).query(({ ctx, input }) =>
        runOperation(async () => {
            const { operations } = authorizedOperations(ctx, "updates:read");
            return readUpdateBatchPlan(
                operations.client,
                operations.updateSources ?? [],
                operations.updateTargets ?? [],
                operations.registry,
                input.source
            );
        })
    ),
    batchRequest: trpc.procedure
        .input(updateBatchRequestSchema)
        .mutation(({ ctx, input }) =>
            runOperation(async () => {
                const { operations, principal } = authorizedOperations(
                    ctx,
                    "updates:apply"
                );
                requireCapability(principal, "jobs:run");
                if (principal.kind === "human")
                    await verifyOperator(ctx, "updates:apply");
                return requestUpdateBatch(
                    operations.client,
                    operations.updateSources ?? [],
                    operations.updateTargets ?? [],
                    operations.registry,
                    `${principal.kind}:${principal.id}`,
                    input
                );
            })
        ),
    policies: trpc.procedure.query(({ ctx }) =>
        runOperation(async () => {
            const { operations } = authorizedOperations(ctx, "updates:read");
            return readUpdatePolicies(operations.client, operations.updateTargets ?? []);
        })
    ),
    policyGroup: trpc.procedure
        .input(updatePolicyGroupSchema)
        .mutation(({ ctx, input }) =>
            runOperation(async () => {
                const { operations, principal } = authorizedOperations(
                    ctx,
                    "updates:configure"
                );
                await verifyOperator(ctx, "updates:configure");
                return writeUpdatePolicyGroup(
                    operations.client,
                    operations.updateTargets ?? [],
                    `${principal.kind}:${principal.id}`,
                    input
                );
            })
        ),
    policy: trpc.procedure.input(updatePolicySchema).mutation(({ ctx, input }) =>
        runOperation(async () => {
            const { operations, principal } = authorizedOperations(
                ctx,
                "updates:configure"
            );
            await verifyOperator(ctx, "updates:configure");
            await writeUpdatePolicy(
                operations.client,
                operations.updateTargets ?? [],
                `${principal.kind}:${principal.id}`,
                input
            );
            return { updated: true };
        })
    ),
    request: trpc.procedure.input(updateRequestSchema).mutation(({ ctx, input }) =>
        runOperation(async () => {
            const { operations, principal } = authorizedOperations(ctx, "updates:apply");
            requireCapability(principal, "jobs:run");
            if (principal.kind === "human") await verifyOperator(ctx, "updates:apply");
            const target = operations.updateTargets?.find(
                (item) => item.id === input.target
            );
            const handler = operations.registry.get(`updates.install.${input.target}`);
            if (
                target?.driver.kind === "home-assistant" &&
                target.driver.item === "ha:os" &&
                principal.kind !== "human"
            )
                throw new OperationFailure(
                    "FORBIDDEN",
                    "A verified operator must confirm the Home Assistant VM restart."
                );
            if (!target || !handler)
                throw new OperationFailure(
                    "PRECONDITION_FAILED",
                    "This update target is not configured for installation."
                );
            return requestUpdate(
                operations.client,
                target,
                handler,
                `${principal.kind}:${principal.id}`,
                input
            );
        })
    ),
    inventory: trpc.procedure.query(({ ctx }) =>
        runOperation(async () => {
            const { operations } = authorizedOperations(ctx, "updates:read");
            return readUpdateSources(operations.client, operations.updateSources ?? []);
        })
    ),
    list: trpc.procedure.input(updateListSchema).query(({ ctx, input }) =>
        runOperation(async () => {
            const { operations } = authorizedOperations(ctx, "updates:read");
            if (!operations.updateSources?.some((source) => source.id === input.source))
                throw new OperationFailure(
                    "NOT_FOUND",
                    "This update source is not configured."
                );
            const report = await readUpdateReport(operations.client, input.source);
            const stale = staleUpdateReport(report);
            const matches = (report?.items ?? []).filter(
                (item) =>
                    (input.category === "all" ||
                        (input.category === "toolchains") ===
                            (item.kind === "runtime")) &&
                    (input.state === "all" || item.status !== "current" || stale) &&
                    item.name.toLowerCase().includes(input.search.toLowerCase()) &&
                    (input.sort || !input.after || item.id > input.after)
            );
            const sorted = input.sort
                ? sortedInventory(
                      matches,
                      {
                          name: (item) => item.name,
                          kind: (item) => item.kind,
                          installed: (item) => item.installed,
                          available: (item) => item.available,
                          status: (item) => (stale ? null : item.status),
                      },
                      input.sort,
                      input.cursor,
                      input.limit
                  )
                : null;
            const items =
                sorted?.items ??
                matches
                    .toSorted((left, right) => (left.id < right.id ? -1 : 1))
                    .slice(0, input.limit);
            const reviewKeys = new Map<string, string>();
            const rows = items.map((item) => {
                const targets = (operations.updateTargets ?? []).filter(
                    (target) =>
                        target.source === input.source &&
                        matchesUpdateTarget(target, item)
                );
                if (
                    item.status === "available" &&
                    targets.length === 1 &&
                    targets[0]?.driver.kind === "apt"
                )
                    reviewKeys.set(item.id, automaticUpdateKeys(targets[0], item).key);
                return {
                    ...item,
                    control:
                        report && targets.length === 1 && targets[0]
                            ? updateControl(targets[0], report, item)
                            : null,
                };
            });
            const reviewJobs =
                reviewKeys.size > 0
                    ? await operations.client<{ key: string }[]>`
                SELECT idempotency_key AS key FROM job_runs WHERE state='cancelled'
                AND message=${manualApprovalMessage} AND idempotency_key=ANY(${operations.client.array([...reviewKeys.values()], "TEXT")})`
                    : [];
            const needsReview = new Set(reviewJobs.map((run) => run.key));
            return {
                items: rows.map((item) => ({
                    ...item,
                    manualReview: needsReview.has(reviewKeys.get(item.id) ?? ""),
                })),
                stale,
                nextSortCursor: sorted?.nextSortCursor ?? null,
                nextCursor:
                    matches.length > input.limit ? (items.at(-1)?.id ?? null) : null,
            };
        })
    ),
    publish: trpc.procedure.input(updateReportSchema).mutation(({ ctx, input }) =>
        runOperation(async () => {
            const { operations, principal } = authorizedOperations(
                ctx,
                "updates:publish"
            );
            if (principal.kind !== "automation")
                throw new OperationFailure(
                    "FORBIDDEN",
                    "Update reports require a scoped automation account."
                );
            const sources = (operations.updateSources ?? []).filter(
                (source) => source.publisher !== null && source.publisher === principal.id
            );
            const source = sources.length === 1 ? sources[0] : undefined;
            if (!source)
                throw new OperationFailure(
                    "FORBIDDEN",
                    "This account is not registered as an update source."
                );
            const time = Date.parse(input.capturedAt);
            const receivedAt = Date.now();
            if (
                time > receivedAt + 60_000 ||
                time < receivedAt - 3_600_000 ||
                (input.rebootObservedAt !== undefined &&
                    (Date.parse(input.rebootObservedAt) > time ||
                        Date.parse(input.rebootObservedAt) < time - 60_000)) ||
                (input.repositoryMetadataAt !== null &&
                    Date.parse(input.repositoryMetadataAt) > time + 60_000) ||
                new Set(input.items.map((item) => item.id)).size !== input.items.length ||
                input.items.some((item) => !input.coveredKinds.includes(item.kind))
            )
                throw new OperationFailure(
                    "BAD_REQUEST",
                    "Update report timestamps or item identities are invalid."
                );
            // Only a worker SSH observation can qualify current APT state for installation.
            const { aptObservedAt: _untrustedAptObservation, ...published } = input;
            const observation = {
                ...published,
                items: input.items.map((item) => {
                    const {
                        availableImage: _image,
                        installedVersion: _installed,
                        availableVersion: _version,
                        candidateVerified: _verified,
                        digestOnly: _digest,
                        ...software
                    } = item;
                    return software;
                }),
            };
            return operations.client.begin(async (transaction) => {
                await lockQueue(transaction);
                const [row] = await transaction<
                    { key: string }[]
                >`INSERT INTO operation_snapshots (key, value, captured_at) VALUES (${`updates:${source.id}`}, ${JSON.stringify(observation)}::text::jsonb, ${new Date(time)}) ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, captured_at = EXCLUDED.captured_at WHERE operation_snapshots.captured_at < EXCLUDED.captured_at RETURNING key`;
                if (row && input.rebootRequired !== undefined) {
                    // Accepted publisher clock skew must not outrank a later local
                    // installation receipt. Retain the publisher watermark separately.
                    const observedAt = new Date(
                        Math.min(
                            Date.parse(input.rebootObservedAt ?? input.capturedAt),
                            receivedAt
                        )
                    ).toISOString();
                    await recordRestartObservation(
                        transaction,
                        source.id,
                        input.rebootRequired,
                        observedAt
                    );
                }
                const checker = row && operations.registry.get("updates.releases");
                if (checker)
                    await queueUpdateCheck(
                        transaction,
                        checker.definition,
                        `updates-publication:${source.id}:${input.capturedAt}`
                    );
                return { accepted: Boolean(row) };
            });
        })
    ),
});
