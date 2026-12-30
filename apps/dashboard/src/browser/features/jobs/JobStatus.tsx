import type { JobState } from "@homelab/contracts/operations";
import { Badge } from "@homelab/ui";

import { jobStateLabels } from "./jobPresentation";

const tones = {
    queued: "info",
    running: "info",
    succeeded: "positive",
    failed: "danger",
    timed_out: "danger",
    cancelled: "neutral",
} as const;

/**
 * Keep run state presentation consistent across lists and details.
 * @returns A compact semantic status badge that never stretches in mobile rows.
 */
export function JobStatus({
    run,
    stale = false,
}: {
    readonly stale?: boolean;
    readonly run: {
        readonly state: JobState | "needs_review";
        readonly cancelRequested?: boolean;
        readonly hasWarnings?: boolean;
        readonly action?: string;
        readonly attempt?: number;
    };
}) {
    const { state, hasWarnings } = run;
    if (state === "needs_review") return <Badge tone="warning">Needs review</Badge>;
    if (stale && (state === "queued" || state === "running"))
        return <Badge tone="warning">Stale</Badge>;
    if (run.cancelRequested && (state === "running" || state === "queued"))
        return <Badge tone="warning">Stopping</Badge>;
    if (state === "queued" && (run.attempt ?? 0) > 0)
        return <Badge tone="info">Retry queued</Badge>;
    if (state === "succeeded" && hasWarnings)
        return (
            <Badge tone="warning">
                {run.action === "updates.releases" ||
                run.action === "homelab.dependencies"
                    ? "Incomplete"
                    : "Warnings"}
            </Badge>
        );
    return <Badge tone={tones[state]}>{jobStateLabels[state]}</Badge>;
}
