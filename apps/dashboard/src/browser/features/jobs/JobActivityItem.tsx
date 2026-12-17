import type { JobSummary } from "@homelab/contracts/operations";
import { BreakableName, IconButton, OpenArrow, Timestamp } from "@homelab/ui";
import { CheckCircle2, CircleAlert, Clock3, LoaderCircle, X } from "lucide-react";

import { JobStatus } from "./JobStatus";

const descriptions: Partial<Record<JobSummary["state"], string>> = {
    failed: "Open the run for details.",
    timed_out: "Execution exceeded its time limit.",
};

const presentation = {
    queued: { icon: Clock3, color: "text-accent-400" },
    running: { icon: LoaderCircle, color: "text-accent-400 motion-safe:animate-spin" },
    succeeded: { icon: CheckCircle2, color: "text-emerald-400" },
    failed: { icon: CircleAlert, color: "text-red-400" },
    timed_out: { icon: CircleAlert, color: "text-red-400" },
    cancelled: { icon: Clock3, color: "text-primary-400" },
} as const;

/**
 * Present one worker-owned status without triggering or retrying the underlying operation.
 * @returns A keyboard-accessible run link with progress and an independent dismiss control.
 */
export function JobActivityItem({
    run,
    unavailable,
    onSelect,
    onDismiss,
}: {
    readonly run: Pick<
        JobSummary,
        "label" | "state" | "message" | "createdAt" | "finishedAt"
    > &
        Partial<
            Pick<
                JobSummary,
                "startedAt" | "cancelRequested" | "hasWarnings" | "action" | "attempt"
            >
        >;
    readonly unavailable: boolean;
    readonly onSelect: () => void;
    readonly onDismiss: () => void;
}) {
    const active = run.state === "queued" || run.state === "running";
    const detail = run.message ?? descriptions[run.state];
    const { icon: Icon, color } =
        (unavailable && active) || (run.state === "succeeded" && run.hasWarnings)
            ? { icon: CircleAlert, color: "text-amber-400" }
            : presentation[run.state];
    return (
        <div className="action-row items-center border-t border-primary-700">
            <button
                type="button"
                aria-label={`View ${run.label}`}
                onClick={onSelect}
                className="group flex min-w-0 flex-1 cursor-pointer items-center gap-2 px-2 py-3 text-left focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300"
            >
                <Icon
                    size={18}
                    aria-hidden="true"
                    className={`h-5 shrink-0 self-start ${color}`}
                />
                <span className="min-w-0 flex-1">
                    <span className="flow-root text-sm font-semibold text-pretty wrap-anywhere">
                        <span className="float-end ms-2 flex max-w-1/2">
                            <JobStatus run={run} stale={unavailable} />
                        </span>
                        <BreakableName>{run.label}</BreakableName>
                    </span>
                    {detail && (
                        <span
                            aria-live="polite"
                            aria-atomic="true"
                            className="mt-1 block text-xs wrap-anywhere text-primary-400"
                        >
                            {detail}
                        </span>
                    )}
                    <span className="mt-1 block text-xs text-primary-400 tabular-nums">
                        <Timestamp
                            value={run.finishedAt ?? run.startedAt ?? run.createdAt}
                        />
                    </span>
                </span>
                <OpenArrow className="text-primary-400 group-hover:text-accent-300 group-focus-visible:text-accent-300" />
            </button>
            {!active && (
                <IconButton icon={X} label={`Dismiss ${run.label}`} onClick={onDismiss} />
            )}
        </div>
    );
}
