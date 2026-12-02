import type { UpdateItem, UpdateReport, UpdateSource } from "@homelab/contracts/updates";
import type { SQL, TransactionSQL } from "bun";
import * as v from "valibot";

import { enqueueJob } from "../../jobs/queue";
import type { JobDefinition, JobHandler } from "../../jobs/types";
import { publishNotification } from "../../notifications/publish";
import { readAptObservation } from "./apt";
import type { UpdateTarget } from "./configuration";
import { checkHomeAssistantSource } from "./homeAssistantObservation";
import { observeHostSoftware } from "./hostSoftware";
import { type ImageUpdate, resolveImageUpdate } from "./registry";
import { compareRelease, latestRelease } from "./releases";

async function cachedLookup<T>(
    cache: Map<string, Promise<T>>,
    key: string,
    signal: AbortSignal,
    started: number,
    lookup: (deadline: AbortSignal) => Promise<T>
): Promise<T> {
    let promise = cache.get(key);
    if (!promise) {
        const attempt = () => {
            signal.throwIfAborted();
            const remaining = 30_000 - (Date.now() - started);
            if (remaining <= 0) throw new Error("Source lookup budget reached");
            return lookup(
                AbortSignal.any([signal, AbortSignal.timeout(Math.min(8000, remaining))])
            );
        };
        // Share one bounded retry with every identical observation. A temporary
        // registry failure must not leave an otherwise current image unchecked
        // until the next hourly run; cancellation and source budgets still apply.
        promise = attempt().catch(() => attempt());
        cache.set(key, promise);
    }
    return promise;
}

/**
 * Compare observed versions with official releases, isolating individual lookup failures.
 * @param report - Installed inventory from a registered read-only publisher.
 * @param signal - Job deadline and cancellation.
 * @param releases - Per-job feed cache shared across hosts, never across worker runs.
 * @param request - HTTP boundary replaceable with isolated registry/feed fixtures.
 * @returns A new report with unavailable feeds explicit, never guessed up to date.
 */
export async function resolveUpdates(
    report: UpdateReport,
    signal: AbortSignal,
    releases: Map<string, Promise<string>> = new Map(),
    request: typeof fetch = fetch
): Promise<UpdateReport> {
    const images = new Map<string, Promise<ImageUpdate | null>>();
    const items: UpdateItem[] = report.items.map((item) => ({
        ...item,
        candidateVerified: false,
    }));
    const started = Date.now();
    let index = 0;
    const lane = async () => {
        while (index < report.items.length) {
            const position = index++;
            const item = report.items[position];
            if (!item) return;
            signal.throwIfAborted();
            if (!item.release && !item.image) {
                continue;
            }
            try {
                if (Date.now() - started > 30_000)
                    throw new Error("Source lookup budget reached");
                let available: string | null;
                let availableImage: string | undefined;
                let installedVersion: string | undefined;
                let availableVersion: string | undefined;
                let digestOnly: boolean | undefined;
                let imageCurrent: boolean | undefined;
                if (item.release) {
                    const key =
                        item.release === "nextcloud"
                            ? JSON.stringify([item.release, item.installed])
                            : item.release;
                    const release = item.release;
                    available = await cachedLookup(
                        releases,
                        key,
                        signal,
                        started,
                        (deadline) =>
                            latestRelease(release, deadline, request, item.installed)
                    );
                } else {
                    const key = JSON.stringify([
                        item.image,
                        item.installed,
                        item.imageTag,
                        item.platform,
                    ]);
                    const candidate = await cachedLookup(
                        images,
                        key,
                        signal,
                        started,
                        (deadline) => resolveImageUpdate(item, deadline, request)
                    );
                    available = candidate?.imageId ?? null;
                    availableImage = candidate?.reference;
                    installedVersion = candidate?.installedVersion;
                    availableVersion = candidate?.availableVersion;
                    digestOnly = candidate?.digestOnly;
                    imageCurrent = candidate?.current;
                }
                let status: UpdateItem["status"] = "unknown";
                if (available !== null)
                    status =
                        (imageCurrent ?? available === item.installed)
                            ? "current"
                            : "available";
                if (available !== null && item.release)
                    status = compareRelease(item.installed, available);
                const {
                    availableImage: _previous,
                    installedVersion: _installed,
                    availableVersion: _version,
                    digestOnly: _digest,
                    ...observation
                } = item;
                items[position] = {
                    ...observation,
                    available,
                    status,
                    candidateVerified: available !== null,
                    ...(installedVersion ? { installedVersion } : {}),
                    ...(availableVersion ? { availableVersion } : {}),
                    ...(digestOnly ? { digestOnly: true } : {}),
                    ...(item.kind === "container" && item.image?.includes("@")
                        ? {
                              pinned: true,
                              held: item.pinned === undefined ? false : item.held,
                          }
                        : {}),
                    ...(availableImage ? { availableImage } : {}),
                };
            } catch {
                signal.throwIfAborted();
                const {
                    availableImage: _previous,
                    installedVersion: _installed,
                    availableVersion: _version,
                    digestOnly: _digest,
                    ...observation
                } = item;
                items[position] = {
                    ...observation,
                    candidateVerified: false,
                    available: null,
                    status: "unknown",
                };
            }
        }
    };
    await Promise.all(Array.from({ length: 4 }, lane));
    return { ...report, items };
}

/**
 * Coalesce automatic release checks while retaining a follow-up to running work.
 * @param transaction - Queue-locked dashboard transaction, shared with its triggering write.
 * @param definition - The registered read-only update-check policy.
 * @param key - Stable identity of the accepted publication or superseded check.
 * @returns Completion after queue admission, or no change when queued/disabled.
 */
export async function queueUpdateCheck(
    transaction: TransactionSQL,
    definition: JobDefinition,
    key: string
): Promise<void> {
    const [schedule] = await transaction<{ enabled: boolean }[]>`
        SELECT enabled FROM job_schedules WHERE action = 'updates.releases'`;
    const [pending] = await transaction<{ id: string }[]>`
        SELECT id FROM job_runs WHERE action = 'updates.releases' AND state = 'queued'
        AND NOT cancel_requested AND payload->>'source' IS NULL LIMIT 1`;
    // A queued checker reads the newest reports. A running one may already have
    // read this source, so do not let it suppress a needed follow-up.
    if (schedule?.enabled !== false && !pending)
        await enqueueJob(transaction, definition, "system:updates", key);
}

/**
 * Register read-only release lookups for hourly and publication-triggered checks.
 * @param sources - Configured publisher and worker-collected sources.
 * @param client - Dashboard-only state.
 * @param request - Release/registry HTTP boundary, replaceable with loopback fixtures.
 * @param targets - Registered connections for live APT and Home Assistant observations.
 * @param inspectApt - Read-only host boundary, replaced by fixtures in tests.
 * @returns A bounded read-only update checker; installation remains separate.
 */
export function updatesJob(
    sources: readonly UpdateSource[],
    client: SQL,
    request: typeof fetch = fetch,
    targets: readonly UpdateTarget[] = [],
    inspectApt = readAptObservation
): JobHandler {
    const inputSchema = v.strictObject({
        source: v.optional(v.pipe(v.string(), v.minLength(1), v.maxLength(100))),
        purpose: v.optional(v.literal("prepare")),
    });
    const handler: JobHandler = {
        definition: {
            key: "updates.releases",
            label: "Check available updates",
            description:
                "Compare observed software versions and public image tags without installing updates.",
            resourceClass: "network",
            capability: "updates:refresh",
            resourceKeys: ["snapshot:updates"],
            timeoutMs: Math.min(
                3_540_000,
                120_000 +
                    sources.length * 60_000 +
                    sources.filter((source) => source.publisher === null).length *
                        90_000 +
                    Math.ceil(
                        targets.filter((target) => target.driver.kind === "apt").length /
                            8
                    ) *
                        15_000
            ),
            attemptLimit: 2,
            retrySafe: true,
            intervalSeconds: 3600,
            validate: (input) => v.parse(inputSchema, input),
        },
        execute: async (payload, context) => {
            const input = v.parse(inputSchema, payload);
            if (input.source && !sources.some((source) => source.id === input.source))
                throw new Error("Unknown update source");
            const releases = new Map<string, Promise<string>>();
            const aptChecks: (() => Promise<void>)[] = [];
            let superseded = false;
            const history = await client<
                { key: string; time: number }[]
            >`SELECT key, extract(epoch FROM captured_at)::float8 AS time FROM operation_snapshots WHERE key LIKE 'updates.resolved:%'`;
            const lastChecked = (id: string) =>
                history.find((row) => row.key === `updates.resolved:${id}`)?.time ?? 0;
            for (const source of sources
                .filter((source) => !input.source || source.id === input.source)
                .toSorted(
                    (left, right) => lastChecked(left.id) - lastChecked(right.id)
                )) {
                if (source.publisher === null) {
                    const target = targets.find(
                        (entry) =>
                            entry.source === source.id &&
                            entry.driver.kind === "home-assistant"
                    );
                    const current = await checkHomeAssistantSource(
                        client,
                        source,
                        target,
                        context
                    );
                    if (!current) {
                        superseded = true;
                        if (
                            !(await context.commit(
                                (transaction) =>
                                    queueUpdateCheck(
                                        transaction,
                                        handler.definition,
                                        `updates-superseded:${context.runId}:${source.id}`
                                    ),
                                true
                            ))
                        )
                            throw new Error("Update checker ownership changed");
                    }
                    continue;
                }
                const [row] = await client<
                    { value: UpdateReport }[]
                >`SELECT value FROM operation_snapshots WHERE key = ${`updates:${source.id}`} AND captured_at > now() - interval '26 hours'`;
                if (!row) {
                    if (input.source && input.purpose === "prepare")
                        throw new Error(
                            "A current source inventory is required to prepare updates."
                        );
                    continue;
                }
                await context.reportProgress(
                    `Checking available versions for ${source.label}.`
                );
                const localTargets = targets.filter(
                    (target) => target.source === source.id
                );
                const aptTargets = localTargets.filter(
                    (target) => target.driver.kind === "apt"
                );
                if (aptTargets.length > 1)
                    throw new Error("APT observation target is ambiguous");
                const aptTarget = row.value.coveredKinds.includes("os")
                    ? aptTargets[0]
                    : undefined;
                const hostTarget = aptTargets[0] ?? localTargets[0];
                let observed = row.value;
                let unavailableItems: UpdateItem[] = [];
                if (hostTarget && observed.coveredKinds.some((kind) => kind !== "os")) {
                    try {
                        observed = await observeHostSoftware(
                            hostTarget,
                            observed,
                            AbortSignal.any([context.signal, AbortSignal.timeout(30_000)])
                        );
                    } catch {
                        context.signal.throwIfAborted();
                        unavailableItems = observed.items
                            .filter((item) => item.kind !== "os")
                            .map((item) => ({
                                id: item.id,
                                name: item.name,
                                kind: item.kind,
                                security: false,
                                held: item.held,
                                installed: "Not reported",
                                available: null,
                                status: "unknown",
                            }));
                        observed = {
                            ...observed,
                            complete: false,
                            items: observed.items.filter((item) => item.kind === "os"),
                        };
                        await context.reportProgress(
                            `Current software inventory for ${source.label} could not be read.`
                        );
                    }
                }
                const resolved = await resolveUpdates(
                    observed,
                    context.signal,
                    releases,
                    request
                );
                resolved.items.push(...unavailableItems);
                const check = async () => {
                    context.signal.throwIfAborted();
                    let report = resolved;
                    let aptUnavailable = false;
                    if (aptTarget) {
                        await context.reportProgress(
                            `Reading current installed packages and candidates for ${source.label}.`
                        );
                        try {
                            const apt = await inspectApt(
                                aptTarget,
                                AbortSignal.any([
                                    context.signal,
                                    AbortSignal.timeout(15_000),
                                ])
                            );
                            report = {
                                ...resolved,
                                repositoryMetadataAt: apt.repositoryMetadataAt,
                                aptObservedAt: new Date().toISOString(),
                                items: [
                                    ...resolved.items.filter(
                                        (item) => item.kind !== "os"
                                    ),
                                    ...apt.items.map((item) => ({
                                        ...item,
                                        candidateVerified: false,
                                    })),
                                ],
                            };
                        } catch {
                            // Cancellation ends the whole job; an unreachable host only
                            // invalidates that source. Never retain its last eligible plan.
                            context.signal.throwIfAborted();
                            aptUnavailable = true;
                            const { aptObservedAt: _previous, ...unavailable } = resolved;
                            report = { ...unavailable, complete: false };
                            await context.reportProgress(
                                `Current package status for ${source.label} is unavailable; this source is excluded from updates.`
                            );
                        }
                    }
                    if (
                        !(await context.commit(async (transaction) => {
                            // Receipts change installed versions without changing the
                            // publisher timestamp. Fence the complete observation,
                            // locking raw then resolved just like receipt persistence.
                            const [unchanged] = await transaction<
                                { key: string }[]
                            >`SELECT key FROM operation_snapshots WHERE key = ${`updates:${source.id}`} AND value = ${JSON.stringify(row.value)}::text::jsonb FOR UPDATE`;
                            if (!unchanged) {
                                superseded = true;
                                await queueUpdateCheck(
                                    transaction,
                                    handler.definition,
                                    `updates-superseded:${context.runId}:${source.id}:${new Bun.CryptoHasher("sha256").update(JSON.stringify(row.value)).digest("hex")}`
                                );
                                return;
                            }
                            await transaction`INSERT INTO operation_snapshots (key, value, captured_at) VALUES (${`updates.resolved:${source.id}`}, ${JSON.stringify(report)}::text::jsonb, now()) ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, captured_at = EXCLUDED.captured_at`;
                            if (aptUnavailable)
                                await publishNotification(transaction, "updates", {
                                    key: `observation-failed:${context.runId}:${source.id}`,
                                    title: `${source.label}: update check unavailable`,
                                    message:
                                        "Current package status could not be read. This source is excluded from updates; other sources can continue.",
                                    severity: "error",
                                    destination: "jobs",
                                });
                        }, true))
                    )
                        throw new Error("Update checker ownership changed");
                };
                if (aptTarget) aptChecks.push(check);
                else await check();
            }
            // Read local APT state after release lookups. At most 100 configured
            // targets in eight lanes fit inside the five-minute observation window.
            let next = 0;
            const lane = async () => {
                while (next < aptChecks.length) {
                    context.signal.throwIfAborted();
                    const check = aptChecks[next++];
                    if (check) await check();
                }
            };
            await Promise.all(
                Array.from({ length: Math.min(8, aptChecks.length) }, lane)
            );
            if (superseded && input.purpose === "prepare") {
                await context.reportProgress(
                    "The inventory changed during preparation. Reopen the update plan to prepare current versions."
                );
                throw new Error("Update inventory changed during preparation");
            }
        },
    };
    return handler;
}
