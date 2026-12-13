import type { JobState } from "@homelab/contracts/operations";

/** Shared wording for individual job badges and aggregate counts. */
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
 * @param compact - Abbreviate user UUIDs in the table. Full identifiers remain in details.
 * @returns A readable actor label.
 */
export function formatJobActor(actor: string, compact = false): string {
    if (compact && /^human:[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/i.test(actor))
        return `User · …${actor.slice(-8)}`;
    return actor.startsWith("human:") ? `User: ${actor.slice(6)}` : actor;
}
