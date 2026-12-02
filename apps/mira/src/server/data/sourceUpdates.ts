import {
    type AvailableSourceUpdate,
    availableSourceUpdates,
    sourceDependencyConfigSchema,
    type sourceUpdateSchema,
} from "@homelab/contracts/sourceDependencies";
import type { SQL } from "bun";
import * as v from "valibot";

import information from "../../../../../package.json";
import { MiraFailure } from "./context";
import type { MiraClaim } from "./queue";

export const stableBunVersion = v.pipe(v.string(), v.regex(/^\d+\.\d+\.\d+$/));
type Source = v.InferOutput<typeof sourceUpdateSchema>;
export type Dependency = {
    id: string;
    name: string;
    version: string;
    source: Source | { kind: "bun" };
};

/**
 * Derive every non-Dependabot source pin from the root manifest.
 * @returns Validated Windows, skill and Bun channel observations; missing feeds fail qualification.
 */
export function buildDependencies(): Dependency[] {
    const entries: Dependency[] = [];
    const configuration = v.parse(sourceDependencyConfigSchema, information.config);
    for (const [group, records] of Object.entries(configuration)) {
        for (const [id, value] of Object.entries(records)) {
            const parsed = value;
            entries.push({
                id: `${group}:${id}`,
                name:
                    (
                        {
                            inno: "Inno Setup",
                            webview2: "WebView2 SDK",
                            browserRuntime: "Mira browser runtime",
                            impeccable: "Impeccable",
                            intent: "Intent",
                        } as Record<string, string>
                    )[id] ?? id,
                version: parsed.version,
                source: parsed.update,
            });
        }
    }
    const bun = information.packageManager.replace(/^bun@/, "");
    v.parse(stableBunVersion, bun);
    entries.push({
        id: "runtime:bun",
        name: "Bun",
        version: bun,
        source: { kind: "bun" },
    });
    return entries;
}

export const dependencies = buildDependencies();
export const fingerprint = new Bun.CryptoHasher("sha256")
    .update(JSON.stringify([dependencies, information.config.skills]))
    .digest("hex");

/** Compare numeric manifest versions from left to right, padding missing components with zero.
 * @param left - Validated numeric source version.
 * @param right - Version to compare against.
 * @returns A positive value when the left version is newer.
 */
export function numericOrder(left: string, right: string): number {
    const a = left.split(".").map(Number);
    const b = right.split(".").map(Number);
    for (let index = 0; index < Math.max(a.length, b.length); index++) {
        const difference = (a[index] ?? 0) - (b[index] ?? 0);
        if (difference) return difference;
    }
    return 0;
}

/**
 * Read the last scheduled source check only when it describes the running manifest.
 * @param client - Operations database; no network or package manager is called here.
 * @returns Stored source observations with explicit freshness, or null before the first compatible check.
 */
export async function buildDependencySnapshot(client: SQL) {
    const [snapshot] = await client<
        {
            value: {
                fingerprint: string;
                items: {
                    id: string;
                    name: string;
                    url: string;
                    pinned: string;
                    available: string | null;
                    status: "available" | "current" | "unknown";
                }[];
            };
            capturedAt: string;
            fresh: boolean;
        }[]
    >`SELECT value, captured_at::text AS "capturedAt", captured_at > now() - interval '2 hours' AS fresh
        FROM operation_snapshots WHERE key = 'homelab.dependencies'`;
    const [lastCheck] = await client<{ state: string }[]>`SELECT state FROM job_runs
        WHERE action = 'homelab.dependencies' AND state NOT IN ('queued', 'running')
        ORDER BY id DESC LIMIT 1`;
    if (snapshot && lastCheck && lastCheck.state !== "succeeded") snapshot.fresh = false;
    return snapshot?.value.fingerprint === fingerprint ? snapshot : null;
}

/** Reproduce the task key for the exact set of versions confirmed in Updates.
 * @param owner - Operator who selected the updates.
 * @param repository - Selected release repository.
 * @param updates - Server-observed rows, in any order.
 * @returns The stable preparation key used by both current and historical tasks.
 */
export function sourcePreparationKey(
    owner: string,
    repository: string,
    updates: readonly AvailableSourceUpdate[]
) {
    const sorted = updates.toSorted((a, b) => a.dependency.localeCompare(b.dependency));
    const digest = new Bun.CryptoHasher("sha256")
        .update(
            JSON.stringify([
                owner,
                repository,
                ...sorted.flatMap((item) => [
                    item.dependency,
                    item.pinned,
                    item.available,
                ]),
            ])
        )
        .digest("hex");
    return `${digest.slice(0, 8)}-${digest.slice(8, 12)}-8${digest.slice(13, 16)}-a${digest.slice(17, 20)}-${digest.slice(20, 32)}`;
}

/** Read the candidates for this run, restricted to the original operator selection for an Updates task.
 * @param client - Product database containing the current inventory and the owned task.
 * @param run - Fenced invocation; tool arguments cannot choose the task or owner.
 * @param repository - Fixed repository the checked plan will target.
 * @returns Fresh candidate rows, or an actionable error when the saved selection changed.
 */
export async function reviewedSourceUpdates(
    client: SQL,
    run: Pick<MiraClaim, "owner" | "taskId">,
    repository: string
) {
    const snapshot = await buildDependencySnapshot(client);
    if (!snapshot?.fresh)
        throw new MiraFailure(
            "CONFLICT",
            "Refresh source dependencies in Updates before preparing a skill change."
        );
    const available = availableSourceUpdates(snapshot.value.items);
    if (!run.taskId) return available;
    const [task] = await client<
        { id: string; key: string | null }[]
    >`SELECT id, preparation_key AS key FROM mira_tasks WHERE id=${run.taskId} AND owner=${run.owner} AND deleted_at IS NULL`;
    if (!task)
        throw new MiraFailure("NOT_FOUND", "The linked task is no longer available.");
    // Before preparation_key was added, Updates used its version-8 key as the task ID.
    const key = task.key ?? (task.id[14] === "8" ? task.id : null);
    if (!key || sourcePreparationKey(run.owner, repository, available) === key)
        return available;
    const single = available.find(
        (item) => sourcePreparationKey(run.owner, repository, [item]) === key
    );
    if (single) return [single];
    throw new MiraFailure(
        "CONFLICT",
        "The versions selected for this task changed. Review the current candidates in Updates."
    );
}
