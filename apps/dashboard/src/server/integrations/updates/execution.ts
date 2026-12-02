import type { UpdateItem } from "@homelab/contracts/updates";
import * as v from "valibot";

import { JobNeedsManualReview } from "../../jobs/types";
import homeAssistantMaintenance from "../maintenance/home_assistant.py" with { type: "text" };
import serviceReport from "../maintenance/service_report.py" with { type: "text" };
import binaryProgram from "./binary.py" with { type: "text" };
import type { UpdateTarget } from "./configuration";
import dockerDependenciesProgram from "./docker_dependencies.py" with { type: "text" };
import homeAssistantProgram from "./home_assistant.py" with { type: "text" };
import homeAssistantUpdate from "./home_assistant_update.py" with { type: "text" };
import { homeAssistantCards } from "./homeAssistantCards";
import nativeProgram from "./native.py" with { type: "text" };
import remoteProgram from "./remote.py" with { type: "text" };
import { requiresLatestConsent } from "./selection";
import stackPublication from "./stack_publication.py" with { type: "text" };
import toolchainProgram from "./toolchain.py" with { type: "text" };

// The fixed modules share one transient interpreter on the selected host.
const program =
    serviceReport +
    "\n" +
    nativeProgram +
    "\n" +
    binaryProgram +
    "\n" +
    toolchainProgram +
    "\n" +
    dockerDependenciesProgram +
    "\n" +
    stackPublication +
    "\n" +
    remoteProgram;

const haProgram = [
    homeAssistantProgram,
    homeAssistantCards,
    homeAssistantMaintenance,
    homeAssistantUpdate,
    remoteProgram,
].join("\n");

const phases = {
    checking: "Checking the installed version and update target.",
    downloading: "Downloading and verifying the approved application release.",
    restarting: "Restarting the application and checking its health.",
    pulling: "Downloading the approved image without changing the running application.",
    configuring: "Saving the new image pin in Compose.",
    installing: "Installing the approved version.",
    stopping_application: "Stopping the application for required update maintenance.",
    verifying: "Verifying the installed version and application health.",
    stopping_dependents:
        "Stopping services that share the application's network or process namespace.",
    rebinding_dependents:
        "Recreating dependent services against the new namespace, preserving their images and data.",
} as const;
export const aptDependencyReviewMessage =
    "The APT plan includes a dependency that needs manual approval. Review the package changes before starting this update manually.";

const refusals = {
    ha_card_unverified:
        "The dashboard card release or its installed checksum could not be verified. Refresh Home Assistant before retrying.",
    ha_candidate_changed:
        "The Home Assistant guest, component or candidate changed. Refresh the source and review the available version.",
    ha_update_rejected:
        "Supervisor rejected the update. Refresh Home Assistant and inspect its job history before trying again.",
    ha_update_unverified:
        "The Home Assistant update was sent once. Its exact installed version and health could not be verified. Check the guest before retrying.",
    release_rate_limited:
        "GitHub has temporarily limited release requests. Retry after the limit resets or configure authenticated release access.",
    release_download_failed:
        "The official release could not be downloaded. No executable has been replaced.",
    native_binary_too_large:
        "The application executable exceeds this updater's supported size limit. Update the dashboard updater before retrying; no installation was started.",
    apt_candidate_changed:
        "The installed package, hold or repository candidate changed. Refresh this host's software report and approve the current version; no installation was started.",
    apt_removal_required:
        "This package update requires removing or replacing another installed package. Review the APT plan on the host before updating; no installation was started.",
    apt_dependency_review: aptDependencyReviewMessage,
    adguard_home_readiness_failed:
        "The approved AdGuard Home version was installed. Its health check still failed after 60 seconds. Check the service and refresh its software report.",
    loki_readiness_failed:
        "The approved Loki version was installed, but readiness did not pass within 60 seconds. Inspect the service and refresh its software report before retrying.",
    openclaw_readiness_failed:
        "The approved OpenClaw version was installed, but readiness did not pass within 60 seconds. Inspect the service and refresh its software report before retrying.",
    openclaw_stop_failed:
        "OpenClaw could not be confirmed stopped. Its update was not started; check the service before retrying.",
    openclaw_update_failed:
        "OpenClaw update or version verification failed. The updater did not restart its service; inspect OpenClaw's update report before recovery.",
    container_changed:
        "The configured container or installed image changed. Refresh the software inventory before updating.",
    local_code_override:
        "Local application code is mounted into this deployment. Review or remove the override before updating its image.",
} as const;
const warningSchema = v.pipe(v.string(), v.maxLength(500));
const affectedServiceSchema = v.object({
    unit: v.pipe(v.string(), v.minLength(1), v.maxLength(255), v.regex(/^[^\p{Cc}]+$/u)),
    invocationId: v.nullable(v.pipe(v.string(), v.regex(/^[a-f0-9]{32}$/))),
});
const restartChangesSchema = v.object({
    bootId: v.pipe(v.string(), v.uuid()),
    services: v.pipe(v.array(affectedServiceSchema), v.maxLength(1024)),
});
const eventSchema = v.variant("complete", [
    v.object({
        complete: v.literal(true),
        installed: v.pipe(v.string(), v.maxLength(300)),
        rebootRequired: v.nullable(v.boolean()),
        health: v.optional(v.picklist(["passed", "not-checked", "preserved-stopped"])),
        warnings: v.optional(v.pipe(v.array(warningSchema), v.maxLength(10))),
        restartChanges: v.optional(v.nullable(restartChangesSchema)),
        containerId: v.optional(v.pipe(v.string(), v.regex(/^[a-f0-9]{64}$/))),
    }),
    v.object({
        complete: v.literal(false),
        reason: v.optional(
            v.picklist(Object.keys(refusals) as (keyof typeof refusals)[])
        ),
    }),
]);
const progressSchema = v.object({
    phase: v.picklist(Object.keys(phases) as (keyof typeof phases)[]),
});
const containerIdentity = v.pipe(v.string(), v.regex(/^[a-f0-9]{64}$/));
const recreatedContainerSchema = v.strictObject({
    previousId: containerIdentity,
    containerId: containerIdentity,
    installed: v.pipe(v.string(), v.regex(/^sha256:[a-f0-9]{64}$/)),
});
const recreatedContainersSchema = v.strictObject({
    recreatedContainers: v.pipe(v.array(recreatedContainerSchema), v.maxLength(30)),
});
export interface UpdateReceipt {
    readonly restartChanges?: v.InferOutput<typeof restartChangesSchema> | null;
    readonly health?: "passed" | "not-checked" | "preserved-stopped";
    readonly warnings?: readonly string[];
    readonly installed: string;
    readonly rebootRequired: boolean | null;
    readonly containerId?: string;
    readonly recreatedContainers?: readonly {
        previousId: string;
        containerId: string;
        installed: string;
    }[];
}
export type UpdateInstallMode = "manual" | "automatic" | "digest" | "latest";

/**
 * Match a worker receipt to the installation mode explicitly authorized for the target.
 * @param mode - Confirmed installation mode.
 * @param item - Software observation shown for the request.
 * @param installed - Version verified by the worker after the installation.
 * @returns Whether this receipt can be recorded as a successful update.
 */
export function acceptsInstalledVersion(
    mode: UpdateInstallMode,
    item: UpdateItem,
    installed: string
): boolean {
    if (mode === "latest")
        return (
            installed !== item.installed &&
            /^[A-Za-z0-9][A-Za-z0-9.+_~-]{0,99}$/.test(installed)
        );
    return installed === item.available;
}

export type UpdateExecutor = (
    target: UpdateTarget,
    item: UpdateItem,
    mode: UpdateInstallMode,
    signal: AbortSignal,
    report: (message: string) => Promise<void>
) => Promise<UpdateReceipt>;
const quote = (value: string) => "'" + value.replaceAll("'", String.raw`'\''`) + "'";

/**
 * Build an SSH invocation with explicit host-key verification and no agent/config inheritance.
 * @param target - Deployment-owned host, user and read-only mounted identity/trust paths.
 * @param source - Fixed code-owned Python program; defaults to the update executor.
 * @returns Argument vector; software data travels on stdin, never inside a shell command.
 */
export function updateSshArguments(target: UpdateTarget, source = program): string[] {
    const remote = `${target.sudo ? "sudo -n " : ""}/usr/bin/python3 -c ${quote(source)}`;
    return [
        "/usr/bin/ssh",
        "-F",
        "/dev/null",
        "-T",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=yes",
        "-o",
        "IdentitiesOnly=yes",
        "-o",
        "IdentityAgent=none",
        "-o",
        "ForwardAgent=no",
        "-o",
        "ClearAllForwardings=yes",
        "-o",
        "ConnectTimeout=10",
        "-o",
        "ServerAliveInterval=15",
        "-o",
        "ServerAliveCountMax=2",
        "-o",
        `UserKnownHostsFile=${target.knownHostsFile}`,
        "-i",
        target.identityFile,
        "-p",
        String(target.port),
        "-l",
        target.user,
        "--",
        target.host,
        remote,
    ];
}

/**
 * Run one approved update through a transient fixed program; never retain raw command output.
 * @param target - Exact deployment target, separate from read-only collection access.
 * @param item - Revalidated version observation and immutable candidate.
 * @param mode - Operator or policy authorization for the installation.
 * @param signal - Live worker claim, cancellation and deadline.
 * @param report - Fenced, code-owned progress sink.
 * @returns A verified version receipt; a failure may have partially changed the target.
 */
export const executeUpdate: UpdateExecutor = createUpdateExecutor();

/**
 * Bind an optional server credential to native release downloads over the existing SSH channel.
 * @param githubToken - Worker-only GitHub token; sent on stdin, never in argv or receipts.
 * @returns The shared executor used by every installation entry point.
 */
export function createUpdateExecutor(githubToken?: string): UpdateExecutor {
    return async (target, item, mode, signal, report) => {
        if (requiresLatestConsent(target) !== (mode === "latest"))
            throw new Error("The installation mode does not match the update target");
        signal.throwIfAborted();
        const process = Bun.spawn(
            updateSshArguments(
                target,
                target.driver.kind === "home-assistant" ? haProgram : program
            ),
            {
                stdin: new TextEncoder().encode(
                    JSON.stringify({
                        driver: target.driver,
                        item,
                        automatic: mode === "digest" ? "digest" : mode === "automatic",
                        ...(mode === "latest" ? { installLatest: true } : {}),
                        ...(target.driver.kind === "native" && githubToken
                            ? { githubToken }
                            : {}),
                    })
                ),
                stdout: "pipe",
                stderr: "ignore",
                signal,
                env: { PATH: "/usr/bin:/bin", LANG: "C", HOME: "/nonexistent" },
            }
        );
        let receipt: UpdateReceipt | undefined;
        let recreatedContainers: UpdateReceipt["recreatedContainers"];
        let bytes = 0;
        let pending = "";
        let stage: "waiting" | "checking" | "dispatched" = "waiting";
        try {
            const decoder = new TextDecoder("utf-8", { fatal: true });
            for await (const chunk of process.stdout) {
                bytes += chunk.byteLength;
                if (bytes > 1_048_576)
                    throw new Error("Update receipt exceeded its budget");
                pending += decoder.decode(chunk, { stream: true });
                let end = pending.indexOf("\n");
                while (end !== -1) {
                    const line = pending.slice(0, end);
                    pending = pending.slice(end + 1);
                    const value: unknown = JSON.parse(line);
                    const replacements = v.safeParse(recreatedContainersSchema, value);
                    if (replacements.success) {
                        if (receipt || recreatedContainers)
                            throw new Error("Unexpected namespace receipt");
                        recreatedContainers = replacements.output.recreatedContainers;
                        end = pending.indexOf("\n");
                        continue;
                    }
                    const phase = v.safeParse(progressSchema, value);
                    if (phase.success) {
                        if (receipt)
                            throw new Error("Unexpected update event after completion");
                        if (stage !== "dispatched")
                            stage =
                                phase.output.phase === "checking"
                                    ? "checking"
                                    : "dispatched";
                        await report(phases[phase.output.phase]);
                    } else {
                        const event = v.parse(eventSchema, value);
                        if (!event.complete) {
                            const message = event.reason
                                ? refusals[event.reason]
                                : "Update execution did not complete";
                            if (event.reason) await report(message);
                            if (
                                event.reason === "apt_dependency_review" &&
                                target.driver.kind === "apt" &&
                                mode === "automatic" &&
                                stage === "checking" &&
                                !receipt &&
                                !recreatedContainers
                            )
                                throw new JobNeedsManualReview();
                            throw new Error(message);
                        }
                        if (receipt) throw new Error("Update execution did not complete");
                        receipt = {
                            ...(event.health ? { health: event.health } : {}),
                            ...(event.warnings ? { warnings: event.warnings } : {}),
                            ...(event.restartChanges === undefined
                                ? {}
                                : { restartChanges: event.restartChanges }),
                            installed: event.installed,
                            rebootRequired: event.rebootRequired,
                            ...(event.containerId
                                ? { containerId: event.containerId }
                                : {}),
                            ...(recreatedContainers ? { recreatedContainers } : {}),
                        };
                    }
                    end = pending.indexOf("\n");
                }
            }
            pending += decoder.decode();
            if (
                (await process.exited) !== 0 ||
                pending.trim() ||
                !receipt ||
                !acceptsInstalledVersion(mode, item, receipt.installed)
            )
                throw new Error("Update execution could not be verified");
            return receipt;
        } finally {
            if (process.exitCode === null) process.kill();
            await process.exited;
        }
    };
}
