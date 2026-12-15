import type { ToolContracts } from "@homelab/contracts/generated/tools";
import type { JobState } from "@homelab/contracts/operations";
import {
    Badge,
    Button,
    ConfirmDialog,
    OpenArrow,
    QueryStatus,
    SectionPanel,
    SummaryStrip,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { CircleAlert, Cpu, PanelRightOpen, Pause, Play } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { useOperation } from "../operations/useOperation";
import { jobStateLabels } from "./jobPresentation";
import { WorkerDetails } from "./WorkerDetails";
import { workerOverviewQuery } from "./workerOverviewQuery";

/**
 * Display durable worker control, all queue counts and the live process inventory.
 * @returns A pause control that stops new claims without interrupting active work.
 */
export function WorkerPanel() {
    const [details, setDetails] = useInspectorSelection<true>();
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
    const online = data?.workers.filter((worker) => worker.online).length ?? 0;
    const stale = query.isRefetchError;
    const paused = !stale && data?.control.paused;
    const available = !stale && online > 0;
    const availability = available ? "Online" : "Offline";
    const state = stale ? "Stale" : availability;
    const tone = available ? "positive" : "warning";
    return (
        <>
            <SectionPanel
                title="Workers"
                icon={Cpu}
                badge={
                    data && (
                        <Badge tone={paused ? "neutral" : tone}>
                            {paused ? "Paused" : state}
                        </Badge>
                    )
                }
                actions={
                    data && (
                        <div className="flex items-center gap-2">
                            <Button
                                size="sm"
                                icon={PanelRightOpen}
                                variant="secondary"
                                aria-label="Worker details"
                                title="Worker details"
                                className="@max-[25rem]/section-header:size-11 @max-[25rem]/section-header:px-0"
                                onClick={() => setDetails(true)}
                            >
                                <span className="@max-[25rem]/section-header:sr-only">
                                    Details
                                </span>
                            </Button>
                            <Button
                                size="sm"
                                className="@max-[25rem]/section-header:size-11 @max-[25rem]/section-header:px-0"
                                title={
                                    data.control.paused ? "Resume worker" : "Pause worker"
                                }
                                icon={data.control.paused ? Play : Pause}
                                variant="secondary"
                                aria-label={
                                    data.control.paused ? "Resume worker" : "Pause worker"
                                }
                                disabled={stale}
                                onClick={() => setConfirmation(data.control)}
                            >
                                <span className="@max-[25rem]/section-header:sr-only">
                                    {data.control.paused ? "Resume" : "Pause"}
                                </span>
                            </Button>
                        </div>
                    )
                }
            >
                <QueryStatus query={query} label="Loading worker status…" />
                {data && (
                    <>
                        <SummaryStrip
                            label="Current workload"
                            items={[
                                {
                                    label: jobStateLabels.queued,
                                    value: stale ? "—" : count("queued"),
                                },
                                {
                                    label: jobStateLabels.running,
                                    value: stale ? "—" : count("running"),
                                    tone: "info",
                                },
                                { label: "Online", value: stale ? "—" : online },
                            ]}
                        />
                        {!stale && data.failuresLastDay > 0 && (
                            <Link
                                to="/jobs"
                                hash="history"
                                hashScrollIntoView={false}
                                search={{ history: "failures24h" }}
                                className="flex min-h-11 items-center gap-2 rounded-lg bg-amber-400/10 px-3 py-2 text-sm font-medium text-amber-300 hover:text-amber-100"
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
                                <OpenArrow />
                            </Link>
                        )}
                        {paused && (
                            <p className="rounded-lg border border-primary-700 bg-surface-card p-3 text-sm text-primary-300">
                                Scheduled submissions and new job claims are paused.
                                Manual requests stay queued until you resume. Running jobs
                                finish normally.
                            </p>
                        )}
                    </>
                )}
            </SectionPanel>
            {details && (
                <WorkerDetails
                    query={query}
                    count={count}
                    onClose={() => setDetails(undefined)}
                />
            )}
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
