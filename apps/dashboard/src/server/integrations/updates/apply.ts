import type { UpdateItem, UpdateReport } from "@homelab/contracts/updates";

import { enqueueJob } from "../../jobs/queue";
import type { JobDefinition, JobExecution } from "../../jobs/types";
import { publishNotification } from "../../notifications/publish";
import { queueUpdateRestarts } from "../maintenance/batch";
import { maintenanceAddress } from "../maintenance/hosts";
import type { UpdateTarget } from "./configuration";
import {
    acceptsInstalledVersion,
    type UpdateExecutor,
    type UpdateInstallMode,
    type UpdateReceipt,
} from "./execution";
import { remapPendingUpdateBatches, type UpdateReceiptScope } from "./receipts";
import { recordRestartObservation, restartObservationTime } from "./restartObservation";

/** Maximum execution time for one installation, shared by individual and bulk jobs. */
export const updateTimeoutMs = 1_500_000;

async function recordResult(
    target: UpdateTarget,
    item: UpdateItem,
    receipt: UpdateReceipt,
    context: JobExecution,
    scope: UpdateReceiptScope
) {
    if (
        !(await context.commit(async (transaction) => {
            const observedAt = await restartObservationTime(transaction);
            for (const source of scope.sources)
                for (const key of [`updates:${source}`, `updates.resolved:${source}`]) {
                    const [row] = await transaction<
                        { value: UpdateReport; checkedAt: string }[]
                    >`SELECT value, captured_at::text AS "checkedAt" FROM operation_snapshots WHERE key=${key} FOR UPDATE`;
                    if (!row) continue;
                    const items = row.value.items.map((previous) => {
                        const replacement = receipt.recreatedContainers?.find(
                            (candidate) =>
                                previous.id === `docker:${candidate.previousId}` &&
                                previous.installed === candidate.installed
                        );
                        if (
                            replacement &&
                            target.driver.kind === "docker" &&
                            previous.kind === "container"
                        )
                            // The worker verified this exact identity's project/service,
                            // image and mounts. Compose container_name is not an identity.
                            return {
                                ...previous,
                                id: `docker:${replacement.containerId}`,
                            };
                        if (
                            source !== target.source ||
                            previous.id !== item.id ||
                            previous.installed !== item.installed
                        )
                            return previous;
                        return {
                            ...previous,
                            installed: receipt.installed,
                            available: receipt.installed,
                            status: "current" as const,
                            ...(item.availableImage
                                ? {
                                      image: item.availableImage,
                                      availableImage: item.availableImage,
                                      pinned: true,
                                  }
                                : {}),
                            ...(receipt.containerId
                                ? { id: `docker:${receipt.containerId}` }
                                : {}),
                            ...(item.availableVersion
                                ? {
                                      installedVersion: item.availableVersion,
                                      availableVersion: item.availableVersion,
                                  }
                                : {}),
                        };
                    });
                    if (items.every((item, index) => item === row.value.items[index]))
                        continue;
                    if (key === `updates.resolved:${source}`)
                        await remapPendingUpdateBatches(
                            transaction,
                            context.runId,
                            source,
                            { ...row.value, checkedAt: row.checkedAt },
                            { ...row.value, items, checkedAt: row.checkedAt },
                            scope.targets
                        );
                    // Receipt time is also a publication watermark: a report collected before
                    // installation must not restore the old version when it arrives late.
                    await transaction`UPDATE operation_snapshots SET value=${JSON.stringify({ ...row.value, items, ...(source === target.source ? { rebootRequired: receipt.rebootRequired, rebootObservedAt: observedAt } : {}) })}::text::jsonb, captured_at=GREATEST(captured_at, now()) WHERE key=${key}`;
                }
            const warnings = [...(receipt.warnings ?? [])];
            if (receipt.restartChanges === null) {
                const sourceKey = new Bun.CryptoHasher("sha256")
                    .update(target.source)
                    .digest("hex");
                const message =
                    "The update was installed, but its service restart requirements could not be measured. Check Restarts for this host.";
                if (warnings.length < 10) warnings.push(message);
                await publishNotification(transaction, "updates", {
                    key: `observation-failed:${context.runId}:service-restarts:${sourceKey}`,
                    title: `${target.source}: check service restarts`,
                    message,
                    severity: "warning",
                    destination: "jobs",
                });
            } else if (receipt.restartChanges?.services.length) {
                await queueUpdateRestarts(transaction, {
                    runId: context.runId,
                    connection: target.id,
                    host: maintenanceAddress(target),
                    ...receipt.restartChanges,
                });
            }
            const result = {
                label: item.name,
                operation: "update",
                installed: receipt.installed,
                health: receipt.health ?? "not-checked",
                rebootRequired: receipt.rebootRequired,
                warnings,
            };
            await transaction`UPDATE job_runs SET results = results || ${JSON.stringify([result])}::text::jsonb WHERE id = ${context.runId} AND jsonb_array_length(results) < 400`;
            await recordRestartObservation(
                transaction,
                target.source,
                receipt.rebootRequired,
                observedAt
            );
            // Application/container updates may observe a flag left by an earlier
            // OS update. Keep the host badge current without attributing that
            // unrelated restart requirement to each successful application job.
            if (target.driver.kind === "apt" && receipt.rebootRequired)
                await publishNotification(transaction, "updates", {
                    key: `reboot:${context.runId}`,
                    title: `${target.label}: restart required`,
                    message:
                        "The update completed. A host restart is required and has not been performed automatically.",
                    severity: "warning",
                    destination: "jobs",
                });
        }, true))
    )
        throw new Error("Update result no longer owns its job");
}

/**
 * Apply one previously authorized candidate and persist only an exact, fenced receipt.
 * @param target - Deployment-owned recipe selected by single or batch admission.
 * @param item - Exact candidate revalidated immediately before this call.
 * @param mode - Confirmed individual or policy-based installation mode.
 * @param context - Current worker claim, cancellation signal and progress sink.
 * @param execute - Worker-only installation boundary or an isolated test replacement.
 * @param scope - Explicit host-bound sources whose verified dependent identities may be reconciled.
 * @param followUp - Inventory check or policy-gated continuation to run after the host lease releases.
 * @returns Completion after the installed version and durable receipt are verified.
 */
export async function applyUpdate(
    target: UpdateTarget,
    item: UpdateItem,
    mode: UpdateInstallMode,
    context: JobExecution,
    execute: UpdateExecutor,
    scope?: UpdateReceiptScope,
    followUp?: { definition: JobDefinition; payload: Record<string, unknown> }
): Promise<void> {
    const signal = AbortSignal.any([
        context.signal,
        AbortSignal.timeout(updateTimeoutMs),
    ]);
    signal.throwIfAborted();
    if (
        !(await context.commit(async (transaction) => {
            if (
                !followUp ||
                (target.driver.kind !== "apt" && target.driver.kind !== "home-assistant")
            )
                return;
            const [run] = await transaction<{ resourceKeys: string[] }[]>`
            SELECT resource_keys AS "resourceKeys" FROM job_runs WHERE id=${context.runId}`;
            if (!run) throw new Error("Update job is unavailable");
            // Queue before installation so partial failures and worker restarts also
            // refresh dependencies. The same host leases defer the read until the
            // entire batch finishes; idempotency keeps one check per job/source.
            await enqueueJob(
                transaction,
                {
                    ...followUp.definition,
                    resourceKeys: [
                        ...new Set([
                            ...followUp.definition.resourceKeys,
                            ...run.resourceKeys,
                        ]),
                    ],
                },
                "system:updates",
                `updates-installed:${context.runId}:${target.source}`,
                followUp.payload
            );
        }, true))
    )
        throw new Error("Update claim expired before execution");
    const receipt = await execute(target, item, mode, signal, context.reportProgress);
    signal.throwIfAborted();
    if (!acceptsInstalledVersion(mode, item, receipt.installed))
        throw new Error("Update receipt does not match the approved version");
    await recordResult(
        target,
        item,
        receipt,
        context,
        scope ?? { sources: [target.source], targets: [target] }
    );
    const count = receipt.restartChanges?.services.length ?? 0;
    await context.reportProgress(
        count
            ? `The installed version has been verified. Restart follow-up recorded for ${count} ${count === 1 ? "service" : "services"}.`
            : "The installed version has been verified."
    );
}
