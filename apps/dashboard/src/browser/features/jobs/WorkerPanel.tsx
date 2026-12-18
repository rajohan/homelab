import type { ToolContracts } from "@homelab/contracts/generated/tools";
import type { JobState } from "@homelab/contracts/operations";
import {
    Badge,
    Button,
    ConfirmDialog,
    Notice,
    OpenArrow,
    QueryStatus,
    SectionHeader,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Activity, CircleAlert, ListChecks, Pause, Play, Timer } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { RelatedLink } from "../../layout/RelatedLink";
import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { useExpired } from "../operations/useExpired";
import { useOperation } from "../operations/useOperation";
import { choice } from "../operator/savedViews";
import { JobHistory } from "./JobHistory";
import { WorkerCapacity } from "./WorkerCapacity";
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
    const expired = useExpired(query.dataUpdatedAt + 30_000);
    const stale = query.isRefetchError || expired;
    const [scope, select] = useState<"active" | "queued" | "running">("active");
    const changed =
        confirmation && (!data || stale || data.control.version !== confirmation.version);
    const command = data?.control.paused ? "Resume worker" : "Pause worker";
    const paused = !stale && data?.control.paused;
    const available = !stale && online > 0;
    const availability = available ? "Online" : "Offline";
    const state = stale ? "Stale" : availability;
    const tone = available ? "positive" : "warning";
    return (
        <>
            <div className="@container/worker">
                <header className="border-b border-primary-700 px-4 py-3 sm:px-5">
                    <SectionHeader
                        icon={ListChecks}
                        title="Workers"
                        compactActions
                        badge={
                            data && (
                                <Badge tone={paused ? "neutral" : tone}>
                                    {paused ? "Paused" : state}
                                </Badge>
                            )
                        }
                        actions={
                            data && (
                                <div className="flex">
                                    <Button
                                        size="sm"
                                        className="@max-[22rem]/worker:size-11 @max-[22rem]/worker:px-0"
                                        icon={data.control.paused ? Play : Pause}
                                        variant="secondary"
                                        title={command}
                                        aria-label={command}
                                        disabled={stale || toggle.isPending}
                                        onClick={() => setConfirmation(data.control)}
                                    >
                                        <span className="@max-[22rem]/worker:sr-only">
                                            {data.control.paused ? "Resume" : "Pause"}
                                        </span>
                                    </Button>
                                </div>
                            )
                        }
                    />
                </header>
                <div className="p-4 empty:hidden sm:p-5">
                    <QueryStatus
                        query={query}
                        label="Loading workers…"
                        source="Workers"
                    />
                </div>
                {data && (
                    <>
                        <div className="worker-status">
                            <fieldset
                                className="worker-counts"
                                aria-label="Current workload"
                            >
                                {(
                                    [
                                        ["queued", "Queued", Timer],
                                        ["running", "Running", Activity],
                                    ] as const
                                ).map(([key, label, Icon]) => (
                                    <button
                                        key={key}
                                        type="button"
                                        aria-pressed={scope === key}
                                        disabled={
                                            scope !== key && (stale || count(key) === 0)
                                        }
                                        onClick={() =>
                                            select(scope === key ? "active" : key)
                                        }
                                    >
                                        <span>
                                            <Icon size={15} aria-hidden="true" />
                                            {label}
                                        </span>
                                        <strong
                                            className={
                                                key === "running" &&
                                                !stale &&
                                                count(key) > 0
                                                    ? "text-accent-300"
                                                    : undefined
                                            }
                                        >
                                            {stale ? "—" : count(key)}
                                        </strong>
                                    </button>
                                ))}
                                <RelatedLink
                                    detail={{ kind: "failures", view: "failures24h" }}
                                    title="Failures and timeouts in the last 24 hours"
                                >
                                    <span>
                                        <CircleAlert size={15} aria-hidden="true" />
                                        Failed · 24h
                                    </span>
                                    <strong
                                        className={
                                            !stale && data.failuresLastDay > 0
                                                ? "text-rose-400"
                                                : undefined
                                        }
                                    >
                                        {stale ? "—" : data.failuresLastDay}
                                    </strong>
                                    <span className="sr-only">
                                        Including timed out jobs
                                    </span>
                                    <OpenArrow />
                                </RelatedLink>
                            </fieldset>
                            <WorkerCapacity
                                workers={data.workers}
                                oldest={data.oldestQueuedAt}
                                stale={stale}
                                onOpen={() => setDetails(true)}
                            />
                        </div>
                        {paused && (
                            <div className="px-4 pb-3 sm:px-5">
                                <Notice tone="neutral">
                                    Scheduled submissions and new job claims are paused.
                                    Manual requests stay queued until you resume. Running
                                    jobs finish normally.
                                </Notice>
                            </div>
                        )}
                    </>
                )}
            </div>
            <div
                id="queue"
                className="scroll-mt-18 border-t border-primary-700 [overflow-anchor:none]"
            >
                <JobHistory
                    view={scope}
                    saved={{
                        scope: choice(scope, ["active", "queued", "running"], select),
                    }}
                />
            </div>
            {details && (
                <WorkerDetails
                    query={query}
                    stale={stale}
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
                    confirmDisabled={!!changed}
                    onClose={() => setConfirmation(undefined)}
                    onConfirm={async () => {
                        if (changed) return;
                        await toggle.mutateAsync({
                            version: confirmation.version,
                            paused: !confirmation.paused,
                        });
                        setConfirmation(undefined);
                    }}
                >
                    {changed && (
                        <Notice tone="warning">
                            Worker status changed or is unavailable. Close and check
                            again.
                        </Notice>
                    )}
                </ConfirmDialog>
            )}
        </>
    );
}
