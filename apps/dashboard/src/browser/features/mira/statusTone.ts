import type { ToolContracts } from "@homelab/contracts/generated/tools";
import type { Badge } from "@homelab/ui";
import type { ComponentProps } from "react";

type Tone = NonNullable<ComponentProps<typeof Badge>["tone"]>;
type JobStatus = NonNullable<
    ToolContracts["mira_activity_list"]["output"]["rows"][number]["jobStatus"]
>;

/** Present the job outcome separately from the tool that submitted the work. */
export const jobStatusLabels = {
    waiting: "Waiting for job",
    verified: "Verified",
    review: "Needs review",
    stopped: "Job stopped",
    unavailable: "Tracking unavailable",
} satisfies Record<JobStatus, string>;

const toolStates: Record<string, string> = {
    succeeded: "Succeeded",
    awaiting_approval: "Awaiting approval",
    approved: "Approved",
    rejected: "Rejected",
    expired: "Expired",
    unknown: "Outcome unknown",
    running: "Running",
    failed: "Failed",
};

/**
 * Show the eventual job outcome when available, otherwise the recorded tool state.
 * @param receipt - Tool submission and optional job outcome from a run or activity.
 * @returns A consistent status label and badge color for both views.
 */
export function toolOutcome(receipt: { state: string; jobStatus?: JobStatus }) {
    const { state, jobStatus } = receipt;
    return {
        label: jobStatus
            ? jobStatusLabels[jobStatus]
            : (toolStates[state] ?? state.replaceAll("_", " ")),
        tone:
            jobStatus === "stopped"
                ? ("danger" as const)
                : miraStatusTone(jobStatus ?? state),
    };
}

const tones: Readonly<Record<string, Tone>> = {
    waiting: "info",
    verified: "positive",
    review: "warning",
    unavailable: "warning",
    queued: "info",
    queued_verification: "info",
    running: "info",
    streaming: "info",
    sending: "info",
    publishing: "info",
    verifying: "info",
    in_progress: "info",
    stopping: "info",
    completed: "positive",
    succeeded: "positive",
    sent: "positive",
    published: "positive",
    submitted: "positive",
    approved: "positive",
    done: "positive",
    failed: "danger",
    interrupted: "warning",
    blocked: "warning",
    needs_attention: "warning",
    verification_required: "warning",
    awaiting_approval: "warning",
    unknown: "warning",
};

/**
 * Share work-state colors across Mira lists, messages, reports and details.
 * @param state - Persisted state; drafts, deliberate stops and unknown new states stay neutral.
 * @returns A semantic badge tone, never an authorization or health decision.
 */
export function miraStatusTone(state: string): Tone {
    return tones[state] ?? "neutral";
}

/**
 * Color the already freshness-checked access label without changing access decisions.
 * @param label - Effective computer or browser status from its existing presentation helper.
 * @returns Active access in green, transitions in blue, and unavailable or pending approval in amber.
 */
export function accessStatusTone(label: string): Tone {
    if (["View only", "Control", "Your control", "Active"].includes(label))
        return "positive";
    if (["Ready to start", "Starting", "Stopping"].includes(label)) return "info";
    if (["Status unavailable", "Unavailable", "Awaiting local approval"].includes(label))
        return "warning";
    return "neutral";
}
