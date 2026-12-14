import type { ToolContracts } from "@homelab/contracts/generated/tools";
import type { JobState } from "@homelab/contracts/operations";
import {
    Badge,
    Button,
    ConfirmDialog,
    DetailEntry,
    DetailFacts,
    DetailList,
    ErrorNotice,
    formatDateTime,
    LoadingState,
    SectionPanel,
    SummaryStrip,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ArrowRight, CircleAlert, Cpu, Pause, Play } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { jobStateLabels } from "./jobPresentation";
import { workerOverviewQuery } from "./workerOverviewQuery";

function processState(worker: { readonly draining: boolean; readonly online: boolean }) {
    if (worker.draining) return "Stopped";
    return worker.online ? "Online" : "Offline";
}

/**
 * Display durable worker control, all queue counts and the live process inventory.
 * @returns A pause control that stops new claims without interrupting active work.
 */
export function WorkerPanel() {
    const [confirmation, setConfirmation] = useState<{
        version: number;
        paused: boolean;
    }>();
    const query = useQuery(workerOverviewQuery);
    const toggle = useOperation(
        (input: ToolContracts["ops_worker_setPaused"]["input"], signal) =>
            api.worker.setPaused.mutate(input, { signal })
    );
    const data = query.data;
    const count = (state: JobState) =>
        data?.counts.find((entry) => entry.state === state)?.count ?? 0;
    const failures = count("failed") + count("timed_out");
    const online = data?.workers.filter((worker) => worker.online) ?? [];
    const availabilityTone = online.length > 0 ? "positive" : "warning";
    const availabilityLabel = online.length > 0 ? "Online" : "Offline";
    return (
        <>
            <SectionPanel
                title="Workers"
                icon={Cpu}
                badge={
                    data && (
                        <Badge tone={data.control.paused ? "neutral" : availabilityTone}>
                            {data.control.paused ? "Paused" : availabilityLabel}
                        </Badge>
                    )
                }
                actions={
                    data && (
                        <Button
                            size="sm"
                            variant="secondary"
                            aria-label={
                                data.control.paused ? "Resume worker" : "Pause worker"
                            }
                            onClick={() => setConfirmation(data.control)}
                        >
                            {data.control.paused ? (
                                <Play size={16} aria-hidden="true" />
                            ) : (
                                <Pause size={16} aria-hidden="true" />
                            )}
                            {data.control.paused ? "Resume" : "Pause"}
                        </Button>
                    )
                }
            >
                {query.isPending && <LoadingState label="Loading worker status…" />}
                {query.isError && <ErrorNotice error={query.error} />}
                {data && (
                    <>
                        <SummaryStrip
                            label="Current workload"
                            items={[
                                { label: jobStateLabels.queued, value: count("queued") },
                                {
                                    label: jobStateLabels.running,
                                    value: count("running"),
                                    tone: "info",
                                },
                                { label: "Online", value: online.length },
                            ]}
                        />
                        {data.failuresLastDay > 0 && (
                            <Link
                                to="/jobs"
                                hash="history"
                                search={{ history: "failures24h" }}
                                className="flex min-h-11 items-center gap-2 rounded-lg bg-amber-400/10 px-3 py-2 text-sm font-medium text-amber-300 hover:underline"
                            >
                                <CircleAlert
                                    size={17}
                                    className="shrink-0"
                                    aria-hidden="true"
                                />
                                <span className="min-w-0 flex-1">
                                    {data.failuresLastDay}{" "}
                                    {data.failuresLastDay === 1 ? "job" : "jobs"} failed
                                    or timed out in the last 24 hours
                                </span>
                                <ArrowRight
                                    size={16}
                                    className="shrink-0"
                                    aria-hidden="true"
                                />
                            </Link>
                        )}
                        {data.control.paused && (
                            <p className="rounded-lg border border-primary-700 bg-surface-card p-3 text-sm text-primary-300">
                                Scheduled submissions and new job claims are paused.
                                Manual requests stay queued until you resume. Running jobs
                                finish normally.
                            </p>
                        )}
                    </>
                )}
                {data && (
                    <details className="rounded-lg border border-primary-700 bg-surface-panel">
                        <summary className="cursor-pointer rounded-lg p-3 text-sm font-medium text-primary-200 focus-visible:outline-2 focus-visible:outline-accent-300">
                            Worker details and history
                        </summary>
                        <div className="px-3 pb-3">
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
                                    className="mt-1 inline-flex min-h-11 items-center gap-2 rounded text-sm text-accent-300 hover:underline"
                                >
                                    View all failures and timeouts ({failures})
                                    <ArrowRight
                                        size={16}
                                        className="shrink-0"
                                        aria-hidden="true"
                                    />
                                </Link>
                            )}
                        </div>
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
                                {
                                    label: "Last heartbeat",
                                    value: (row) => row.heartbeatAt,
                                },
                            ]}
                            empty="No worker processes reported."
                            render={(worker) => (
                                <DetailEntry
                                    name={worker.id.slice(0, 8)}
                                    accessory={
                                        <Badge
                                            tone={
                                                worker.online && !worker.draining
                                                    ? "positive"
                                                    : "neutral"
                                            }
                                        >
                                            {processState(worker)}
                                        </Badge>
                                    }
                                >
                                    <DetailFacts
                                        items={[
                                            {
                                                label: "Active / capacity",
                                                value: `${worker.active} / ${worker.capacity}`,
                                            },
                                            { label: "Version", value: worker.version },
                                            {
                                                label: "Last heartbeat",
                                                value: formatDateTime(worker.heartbeatAt),
                                            },
                                        ]}
                                    />
                                </DetailEntry>
                            )}
                        />
                    </details>
                )}
            </SectionPanel>
            {confirmation && (
                <ConfirmDialog
                    title={confirmation.paused ? "Resume worker?" : "Pause worker?"}
                    description={
                        confirmation.paused
                            ? "Queued jobs can start again. Missed schedule occurrences are combined into at most one run per job."
                            : "All workers will pause until you resume, even after a restart. Running jobs will finish. Queued jobs will wait."
                    }
                    confirmLabel={confirmation.paused ? "Resume worker" : "Pause worker"}
                    variant="primary"
                    onClose={() => setConfirmation(undefined)}
                    onConfirm={async () => {
                        await toggle.mutateAsync({
                            version: confirmation.version,
                            paused: !confirmation.paused,
                        });
                        setConfirmation(undefined);
                    }}
                />
            )}
        </>
    );
}
