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
 * Keep run state presentation consistent across tables and details.
 * @returns A compact semantic status badge that never stretches in mobile rows.
 */
export function JobStatus({
    run,
}: {
    readonly run: {
        readonly state: JobState;
        readonly cancelRequested?: boolean;
        readonly hasWarnings?: boolean;
        readonly action?: string;
    };
}) {
    const { state, hasWarnings } = run;
    if (run.cancelRequested && (state === "running" || state === "queued"))
        return <Badge tone="warning">Stopping</Badge>;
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
