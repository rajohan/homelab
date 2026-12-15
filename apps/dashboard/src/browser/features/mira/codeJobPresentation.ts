import type { MiraCodeJob } from "@homelab/contracts/miraCodeJobs";

const codeJobLabels = {
    draft: "Awaiting review",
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
export function codeJobPhase(job: Pick<MiraCodeJob, "phase" | "state">) {
    if (job.phase === "idle" && job.state !== "draft")
        return job.state === "queued" ? "Waiting for worker" : codeJobLabels[job.state];
    return Object.hasOwn(phases, job.phase)
        ? phases[job.phase]
        : codeJobLabels[job.state];
}
