import type { JobState } from "@homelab/contracts/operations";

/** Shared wording for individual job badges and aggregate counts. */
export const jobFields = [
    { value: "job", label: "Job" },
    { value: "state", label: "Status" },
    { value: "size", label: "Work size" },
    { value: "attempt", label: "Attempt" },
    { value: "time", label: "Submitted" },
    { value: "actor", label: "Requested by" },
] as const;

export const jobStateLabels = {
    queued: "Queued",
    running: "Running",
    succeeded: "Succeeded",
    failed: "Failed",
    timed_out: "Timed out",
    cancelled: "Cancelled",
} satisfies Record<JobState, string>;

/**
 * Present audit actors using user-facing terminology without rewriting stored identifiers.
 * @param actor - The typed actor identifier recorded with a job or audit event.
 * @param compact - Abbreviate user UUIDs in the list. Full identifiers remain in details.
 * @returns A readable actor label.
 */
export function formatJobActor(actor: string, compact = false): string {
    if (compact && /^human:[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/i.test(actor))
        return `User · …${actor.slice(-8)}`;
    if (actor === "operator" || actor === "scheduler" || actor === "worker")
        return actor[0]!.toUpperCase() + actor.slice(1);
    return actor.startsWith("human:") ? `User: ${actor.slice(6)}` : actor;
}

const eventLabels: Readonly<Record<string, string>> = {
    "jobs.enqueue": "Queued",
    "jobs.cancel": "Cancellation requested",
    "jobs.queued": "Queued",
    "jobs.started": "Worker assigned",
    "jobs.progress": "Progress update",
    "jobs.succeeded": "Completed",
    "jobs.failed": "Failed",
    "jobs.cancelled": "Cancelled",
    "jobs.cancel_requested": "Cancellation requested",
    "jobs.timed_out": "Timed out",
    "jobs.retry": "Retry scheduled",
};
/** Summarize a persisted run event for the shared timeline.
 * @param event - Audited lifecycle transition or worker message.
 * @returns A dated entry with its actor and outcome, without access to job payloads.
 */
export function jobEvent(event: {
    id: string;
    action: string;
    message: string | null;
    actor: string;
    createdAt: string;
}) {
    let tone: "danger" | "warning" | "positive" | "neutral" = "neutral";
    if (event.action === "jobs.failed" || event.action === "jobs.timed_out")
        tone = "danger";
    else if (
        event.action === "jobs.retry" ||
        event.action === "jobs.cancel_requested" ||
        event.action === "jobs.cancel"
    )
        tone = "warning";
    else if (event.action === "jobs.succeeded") tone = "positive";
    const label = eventLabels[event.action] ?? event.action;
    return {
        id: event.id,
        time: event.createdAt,
        title: event.message || label,
        tone,
        detail: formatJobActor(event.actor),
        label:
            event.message && event.message !== label && event.action !== "jobs.progress"
                ? label
                : undefined,
    };
}
