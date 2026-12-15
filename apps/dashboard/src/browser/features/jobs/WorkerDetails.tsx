import type { ToolContracts } from "@homelab/contracts/generated/tools";
import type { JobState } from "@homelab/contracts/operations";
import {
    Badge,
    DetailEntry,
    DetailFacts,
    DetailList,
    DetailSection,
    Inspector,
    OpenArrow,
    QueryStatus,
    SummaryStrip,
    Timestamp,
} from "@homelab/ui";
import type { UseQueryResult } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Cpu, History } from "lucide-react";

import { jobStateLabels } from "./jobPresentation";

function processState(worker: { readonly draining: boolean; readonly online: boolean }) {
    if (worker.draining) return "Stopped";
    return worker.online ? "Online" : "Offline";
}

/** Show the same live snapshot as the queue, including the full retention window.
 * @param props - Current worker query and the action that returns to the active jobs.
 * @returns A process inventory and a link to the complete failure history.
 */
export function WorkerDetails({
    query,
    count,
    onClose,
}: {
    readonly query: UseQueryResult<ToolContracts["ops_worker_overview"]["unpagedOutput"]>;
    readonly count: (state: JobState) => number;
    readonly onClose: () => void;
}) {
    const data = query.data;
    const failures = count("failed") + count("timed_out");
    const stale = query.isRefetchError;

    return (
        <Inspector
            title="Worker details"
            icon={Cpu}
            returnTo="activity"
            onClose={onClose}
        >
            <div className="space-y-4">
                <QueryStatus query={query} label="Loading worker status…" />
                {data && (
                    <>
                        <DetailList
                            icon={Cpu}
                            title="Worker processes"
                            rows={data.workers}
                            getKey={(worker) => worker.id}
                            sorts={[
                                { label: "Worker", value: (row) => row.id },
                                {
                                    label: "Status",
                                    value: (row) => processState(row),
                                },
                                {
                                    label: "Active / capacity",
                                    value: (row) => row.active,
                                },
                                { label: "Version", value: (row) => row.version },
                                { label: "Started", value: (row) => row.startedAt },
                                {
                                    label: "Last heartbeat",
                                    value: (row) => row.heartbeatAt,
                                },
                            ]}
                            empty="No worker processes reported."
                            render={(worker) => (
                                <DetailEntry
                                    name={
                                        <span title={worker.id} className="font-mono">
                                            …{worker.id.slice(-8)}
                                        </span>
                                    }
                                    accessory={
                                        <Badge
                                            tone={
                                                !stale && worker.online
                                                    ? "positive"
                                                    : "warning"
                                            }
                                        >
                                            {stale ? "Stale" : processState(worker)}
                                        </Badge>
                                    }
                                >
                                    <DetailFacts
                                        items={[
                                            {
                                                label: "Active / capacity",
                                                value: `${stale ? "—" : worker.active} / ${worker.capacity}`,
                                            },
                                            { label: "Version", value: worker.version },
                                            {
                                                label: "Started",
                                                value: (
                                                    <Timestamp value={worker.startedAt} />
                                                ),
                                            },
                                            {
                                                label: "Last heartbeat",
                                                value: (
                                                    <Timestamp
                                                        value={worker.heartbeatAt}
                                                    />
                                                ),
                                            },
                                        ]}
                                    />
                                </DetailEntry>
                            )}
                        />
                        <DetailSection title="Job history" icon={History}>
                            <SummaryStrip
                                label="Historical job counts"
                                items={(
                                    [
                                        "failed",
                                        "timed_out",
                                        "cancelled",
                                        "succeeded",
                                    ] as const
                                ).map((state) => ({
                                    label: jobStateLabels[state],
                                    value: count(state),
                                }))}
                            />
                            {failures > 0 && (
                                <Link
                                    to="/jobs"
                                    search={{ history: "failures" }}
                                    hash="history"
                                    hashScrollIntoView={false}
                                    onClick={(event) => {
                                        if (
                                            event.button === 0 &&
                                            !event.ctrlKey &&
                                            !event.altKey &&
                                            !event.shiftKey &&
                                            !event.metaKey
                                        )
                                            onClose();
                                    }}
                                    className="arrow-link inline-block min-h-11 max-w-full rounded py-3 text-sm text-pretty text-accent-300 hover:text-link-hover"
                                >
                                    View all failures and timeouts ({failures})
                                    <OpenArrow />
                                </Link>
                            )}
                        </DetailSection>
                    </>
                )}
            </div>
        </Inspector>
    );
}
