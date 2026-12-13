import type { MiraCodeJob } from "@homelab/contracts/miraCodeJobs";

export const codeJobLabels = {
    draft: "Draft",
    queued: "Queued",
    running: "Running",
    completed: "Completed",
    failed: "Failed",
    cancelled: "Cancelled",
    needs_attention: "Needs attention",
} satisfies Record<MiraCodeJob["state"], string>;
export const codeJobCleanupLabels = {
    confirmed: "Confirmed",
    pending: "Pending",
    not_needed: "No sandbox requested",
} as const;
export const codeJobCleanupDescriptions = {
    confirmed: "Sandbox cleanup confirmed",
    pending: "Sandbox cleanup pending",
    not_needed: "No sandbox requested",
} as const;

const phases: Record<string, string> = {
    idle: "Awaiting review",
    admitted: "Preparing job",
    creating: "Starting sandbox",
    created: "Sandbox ready",
    executing: "Running command",
    collecting: "Saving results",
    cleaning: "Removing sandbox",
    closed: "Finished",
};

/** Describe the worker phase, including the time between approval and admission.
 * @param job - Stored state and phase of one code job.
 * @returns A progress label, falling back to the known job state for unfamiliar phases.
 */
export function codeJobPhase(job: MiraCodeJob) {
    if (job.phase === "idle" && job.state !== "draft")
        return job.state === "queued" ? "Waiting for worker" : codeJobLabels[job.state];
    return Object.hasOwn(phases, job.phase)
        ? phases[job.phase]
        : codeJobLabels[job.state];
}
