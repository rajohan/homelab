import {
    updateItemSchema,
    type UpdateReport,
    type UpdateSource,
} from "@homelab/contracts/updates";
import type { SQL } from "bun";
import * as v from "valibot";

import type { JobExecution } from "../../jobs/types";
import { publishNotification } from "../../notifications/publish";
import type { UpdateTarget } from "./configuration";
import helper from "./home_assistant.py" with { type: "text" };
import { homeAssistantCards } from "./homeAssistantCards";
import { observeUpdateTarget } from "./observe";

const inventoryProgram =
    helper +
    homeAssistantCards +
    `
import sys
driver = json.load(sys.stdin)
deadline = time.monotonic() + 75
ha_validate_guest(driver, deadline)
for attempt in range(2):
    stage = "refresh"
    try:
        ha_cli(driver, ["refresh-updates"], deadline)
        stage = "inventory"
        report = ha_inventory(driver, deadline)
        # A UI resource can be unavailable independently of Supervisor-managed updates.
        try:
            report["items"].extend(ha_cards(driver, ["observe"], deadline))
        except (RuntimeError, OSError, ValueError, KeyError, subprocess.TimeoutExpired):
            report["items"].append({"id": "ha:card:bubble-card", "name": "Bubble Card",
                "kind": "application", "installed": "Unknown", "available": None,
                "status": "unknown", "candidateVerified": False})
        print(json.dumps(report))
        break
    except (RuntimeError, OSError, ValueError, KeyError, subprocess.TimeoutExpired):
        # The CLI can time out while Supervisor is fetching its repositories.
        # Only metadata is retried. A successful refresh is required for eligibility.
        if attempt or deadline - time.monotonic() < 10:
            print(json.dumps({"failed": stage}))
            break
        time.sleep(2)
        ha_validate_guest(driver, deadline)
`;

const observationFailures = {
    refresh: "Supervisor did not confirm a refresh of the version and app repositories.",
    inventory: "The guest did not return the complete installed software inventory.",
} as const;

class HomeAssistantObservationError extends Error {}

const observation = v.strictObject({
    complete: v.boolean(),
    items: v.pipe(
        v.array(updateItemSchema),
        v.minLength(3),
        v.maxLength(516),
        v.check((rows) => {
            const ids = new Set(rows.map((row) => row.id));
            return (
                ids.size === rows.length &&
                ["ha:core", "ha:supervisor", "ha:os"].every((id) => ids.has(id)) &&
                rows.every((row) =>
                    row.id === "ha:os"
                        ? row.kind === "os"
                        : row.kind === "application" &&
                          /^ha:(?:core|supervisor|card:bubble-card|addon:[a-z0-9][a-z0-9_-]{0,99})$/.test(
                              row.id
                          )
                )
            );
        })
    ),
});

/**
 * Refresh Supervisor metadata and observe Core, OS, Supervisor and installed add-ons through the verified guest.
 * @param target - Registered HA connection on the owning Proxmox host.
 * @param signal - Current job cancellation and observation deadline.
 * @returns A worker-owned report tied to this read of the Supervisor's installed and available versions.
 */
export async function readHomeAssistantObservation(
    target: UpdateTarget,
    signal: AbortSignal
): Promise<UpdateReport> {
    if (target.driver.kind !== "home-assistant")
        throw new Error("Expected a Home Assistant target");
    const data = v.parse(
        v.union([
            observation,
            v.strictObject({ failed: v.picklist(["refresh", "inventory"]) }),
        ]),
        await observeUpdateTarget(target, inventoryProgram, signal, target.driver)
    );
    if ("failed" in data)
        throw new HomeAssistantObservationError(observationFailures[data.failed]);
    const capturedAt = new Date().toISOString();
    return {
        ...data,
        capturedAt,
        repositoryMetadataAt: capturedAt,
        coveredKinds: ["os", "application"],
    };
}

/**
 * Store an owned source's live versions, or invalidate earlier candidates when the guest becomes unreachable.
 * @param client - Dashboard snapshot store.
 * @param source - Worker-owned update source.
 * @param target - A target using the common guest connection for this source.
 * @param context - Live job ownership and cancellation.
 * @returns False if a concurrent receipt superseded this inspection.
 */
export async function checkHomeAssistantSource(
    client: SQL,
    source: UpdateSource,
    target: UpdateTarget | undefined,
    context: JobExecution
): Promise<boolean> {
    const key = `updates:${source.id}`;
    const [prior] = await client<
        { value: UpdateReport }[]
    >`SELECT value FROM operation_snapshots WHERE key = ${key}`;
    await context.reportProgress(`Checking available versions for ${source.label}.`);
    let report: UpdateReport;
    let failure =
        "Supervisor could not confirm its health or all installed and available versions.";
    try {
        if (!target) throw new Error("Home Assistant guest is not configured");
        report = await readHomeAssistantObservation(
            target,
            AbortSignal.any([context.signal, AbortSignal.timeout(90_000)])
        );
    } catch (error) {
        context.signal.throwIfAborted();
        failure =
            error instanceof HomeAssistantObservationError
                ? error.message
                : "The Home Assistant guest or its inventory response could not be verified.";
        report = {
            capturedAt: prior?.value.capturedAt ?? new Date().toISOString(),
            repositoryMetadataAt: prior?.value.repositoryMetadataAt ?? null,
            coveredKinds: ["os", "application"],
            complete: false,
            items: (prior?.value.items ?? []).map((item) => ({
                ...item,
                candidateVerified: false,
                available: null,
                status: "unknown",
            })),
        };
    }
    let superseded = false;
    if (
        !(await context.commit(async (transaction) => {
            const value = JSON.stringify(report);
            const [saved] = await transaction<{ key: string }[]>`
            INSERT INTO operation_snapshots (key, value, captured_at) VALUES (${key}, ${value}::text::jsonb, ${new Date(report.capturedAt)})
            ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, captured_at = EXCLUDED.captured_at
            WHERE operation_snapshots.value = ${prior ? JSON.stringify(prior.value) : null}::text::jsonb RETURNING key`;
            if (!saved) {
                superseded = true;
                return;
            }
            await transaction`INSERT INTO operation_snapshots (key, value, captured_at)
            VALUES (${`updates.resolved:${source.id}`}, ${value}::text::jsonb, now())
            ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, captured_at = EXCLUDED.captured_at`;
            if (!report.complete && prior?.value.complete !== false) {
                await publishNotification(transaction, "updates", {
                    key: `observation-failed:${context.runId}:${source.id}`,
                    title: `${source.label}: update check incomplete`,
                    message: `${failure} Update installation is paused for this source.`,
                    severity: "error",
                    destination: "jobs",
                });
            }
        }, true))
    )
        throw new Error("Update checker ownership changed");
    if (!report.complete && !superseded) await context.reportProgress(failure);
    return !superseded;
}
