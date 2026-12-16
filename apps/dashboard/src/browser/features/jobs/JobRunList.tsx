import type { JobSummary } from "@homelab/contracts/operations";
import type { TableSort } from "@homelab/contracts/tableSort";
import {
    Button,
    ConfirmDialog,
    FeedRow,
    type InfiniteScrollContinuation,
    SortedList,
    Timestamp,
} from "@homelab/ui";
import { ListChecks, Square } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { formatJobActor } from "./jobPresentation";
import { JobStatus } from "./JobStatus";

/**
 * Render the same run details and cancellation semantics in every history view.
 * @returns A virtualized list with run details and explicit cancellation actions.
 */
export function JobRunList({
    rows,
    stale,
    onSelect,
    continuation,
    sort,
    onSortChange,
}: {
    readonly rows: readonly JobSummary[];
    readonly stale: boolean;
    readonly onSelect: (id: string) => void;
    readonly continuation?: InfiniteScrollContinuation;
    readonly sort?: TableSort | null;
    readonly onSortChange?: (sort: TableSort | null) => void;
}) {
    const [stopping, setStopping] = useState<JobSummary>();
    const cancel = useOperation((id: string, signal) =>
        api.jobs.cancel.mutate({ id }, { signal })
    );
    return (
        <>
            <SortedList
                label="Job runs"
                triggerPrefix="job"
                framed
                rows={rows}
                {...(sort === undefined ? {} : { sort })}
                {...(onSortChange ? { onSortChange } : {})}
                {...(continuation ? { continuation } : {})}
                getKey={(run) => run.id}
                fields={[
                    { value: "job", label: "Job" },
                    { value: "state", label: "Status" },
                    { value: "size", label: "Work size" },
                    { value: "attempt", label: "Attempt" },
                    { value: "time", label: "Queued" },
                    { value: "actor", label: "Requested by" },
                ]}
                renderItem={(run) => {
                    const active = run.state === "queued" || run.state === "running";
                    return (
                        <FeedRow
                            render={(props) => (
                                <button
                                    {...props}
                                    type="button"
                                    id={"job-" + run.id}
                                    onClick={() => onSelect(run.id)}
                                />
                            )}
                            icon={<ListChecks className="text-accent-300" />}
                            detail={
                                <span className="mt-0.5 flex flex-wrap items-center gap-x-3 gap-y-0.5 text-xs leading-5 text-primary-400">
                                    <span className="sr-only">Queued </span>
                                    <Timestamp value={run.createdAt} />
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
                                        <span className="tabular-nums">
                                            Attempt {run.attempt}/{run.attemptLimit}
                                        </span>
                                    )}
                                </span>
                            }
                            status={<JobStatus run={run} stale={stale} />}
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
                                        disabled={cancel.isPending}
                                        onClick={() => setStopping(run)}
                                    >
                                        <span className="sr-only @min-[30rem]:not-sr-only">
                                            Stop
                                        </span>
                                    </Button>
                                )
                            }
                        >
                            <span className="font-medium">
                                <span className="sr-only">Open details for </span>
                                {run.label}
                            </span>
                        </FeedRow>
                    );
                }}
            />
            {stopping && (
                <ConfirmDialog
                    title="Stop this job?"
                    description={
                        stopping.action === "backups.control"
                            ? `Cancel “${stopping.label}” while it is queued? Once Proxmox starts, the job must finish.`
                            : `Stop “${stopping.label}”? Queued work will be cancelled. Running work stops at its next cancellation checkpoint; completed changes are not undone.`
                    }
                    confirmLabel="Stop job"
                    onClose={() => setStopping(undefined)}
                    onConfirm={async () => {
                        await cancel.mutateAsync(stopping.id);
                        setStopping(undefined);
                    }}
                />
            )}
        </>
    );
}
