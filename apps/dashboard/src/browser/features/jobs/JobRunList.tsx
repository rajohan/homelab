import type { JobSummary } from "@homelab/contracts/operations";
import type { TableSort } from "@homelab/contracts/tableSort";
import {
    Button,
    ConfirmDialog,
    type InfiniteScrollContinuation,
    SortedList,
} from "@homelab/ui";
import { Square } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { InventoryRow } from "../operations/InventoryRow";
import { useOperation } from "../operations/useOperation";
import { jobIcon } from "./jobIcon";
import { formatJobActor, jobFields } from "./jobPresentation";
import { JobStatus } from "./JobStatus";
import { WorkDuration } from "./WorkDuration";

/**
 * Render the same run details and cancellation semantics in every history view.
 * @returns A virtualized list with run details and explicit cancellation actions.
 */
export function JobRunList({
    rows,
    selected,
    stale,
    onSelect,
    continuation,
    sort,
    onSortChange,
}: {
    readonly selected: string | undefined;
    readonly rows: readonly JobSummary[];
    readonly stale: boolean;
    readonly onSelect: (id: string) => void;
    readonly continuation?: InfiniteScrollContinuation;
    readonly sort?: TableSort | null;
    readonly onSortChange?: (sort: TableSort | null) => void;
}) {
    const [stopping, setStopping] = useState<JobSummary>();
    const current = stopping && rows.find((row) => row.id === stopping.id);
    const cannotStop =
        stale ||
        !current ||
        current.cancelRequested ||
        (current.state !== "queued" &&
            (current.state !== "running" || current.action === "backups.control"));
    const question =
        stopping &&
        (stopping.action === "backups.control"
            ? `Cancel “${stopping.label}” while it is queued? Once Proxmox starts, the job must finish.`
            : `Stop “${stopping.label}”? Queued work will be cancelled. Running work stops at its next cancellation checkpoint; completed changes are not undone.`);
    const cancel = useOperation((id: string, signal) =>
        api.jobs.cancel.mutate({ id }, { signal })
    );
    return (
        <>
            <SortedList
                label="Job runs"
                triggerPrefix="job"
                className="rounded-none border-0 bg-transparent"
                framed
                rows={rows}
                {...(sort === undefined ? {} : { sort })}
                {...(onSortChange ? { onSortChange } : {})}
                {...(continuation ? { continuation } : {})}
                getKey={(run) => run.id}
                fields={jobFields}
                renderItem={(run) => {
                    const active = run.state === "queued" || run.state === "running";
                    const Icon = jobIcon(run.action);
                    return (
                        <InventoryRow
                            id={"job-" + run.id}
                            title={run.label}
                            onSelect={() => onSelect(run.id)}
                            selected={selected === run.id}
                            icon={<Icon size={18} />}
                            status={<JobStatus run={run} stale={stale} />}
                            time={run.createdAt}
                            timeLabel="Submitted"
                            description={stale && active ? null : run.message}
                            reserveAction={active ? "button" : undefined}
                            accessory={
                                active &&
                                (run.state === "queued" ||
                                    run.action !== "backups.control") &&
                                !run.cancelRequested && (
                                    <Button
                                        size="sm"
                                        icon={Square}
                                        variant="stop"
                                        className="@max-[30rem]:relative @max-[30rem]:mx-1.5 @max-[30rem]:size-8 @max-[30rem]:min-h-0 @max-[30rem]:p-0 @max-[30rem]:after:absolute @max-[30rem]:after:-inset-1.5 pointer-coarse:@min-[30rem]:min-h-11 @max-[30rem]:[&>svg]:size-3.5"
                                        aria-label={`Stop ${run.label}`}
                                        title={`Stop ${run.label}`}
                                        disabled={stale || cancel.isPending}
                                        onClick={() => setStopping(run)}
                                    >
                                        <span className="sr-only @min-[30rem]:not-sr-only">
                                            Stop
                                        </span>
                                    </Button>
                                )
                            }
                        >
                            <span title={formatJobActor(run.requestedBy)}>
                                <span className="sr-only">Requested by </span>
                                {formatJobActor(run.requestedBy, true)}
                            </span>
                            {sort?.id === "size" && (
                                <span className="capitalize">
                                    <span className="sr-only">Work size </span>
                                    {run.resourceClass}
                                </span>
                            )}
                            {(run.attempt > 1 || sort?.id === "attempt") && (
                                <span>
                                    Attempt {run.attempt}/{run.attemptLimit}
                                </span>
                            )}
                            <WorkDuration run={run} stale={stale} />
                        </InventoryRow>
                    );
                }}
            />
            {stopping && (
                <ConfirmDialog
                    confirmDisabled={cannotStop}
                    title="Stop this job?"
                    description={
                        cannotStop
                            ? "Job status changed or is unavailable. Close and check the current status."
                            : (question ?? "")
                    }
                    confirmLabel="Stop job"
                    onClose={() => setStopping(undefined)}
                    onConfirm={async () => {
                        if (cannotStop) return;
                        await cancel.mutateAsync(stopping.id);
                        setStopping(undefined);
                    }}
                />
            )}
        </>
    );
}
