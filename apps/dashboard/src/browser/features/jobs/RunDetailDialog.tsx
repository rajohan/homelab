import {
    DetailFacts,
    DetailSection,
    EmptyState,
    EventTimeline,
    Inspector,
    listContinuation,
    OpenArrow,
    queryRefresh,
    QueryStatus,
    Timestamp,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { ChevronRight, History, Logs, Play } from "lucide-react";

import { api } from "../../api/client";
import { RelatedLink } from "../../layout/RelatedLink";
import { AskMira } from "../operator/AskMira";
import { jobIcon } from "./jobIcon";
import { formatJobActor, jobEvent } from "./jobPresentation";
import { JobStatus } from "./JobStatus";
import { MaintenanceResults } from "./MaintenanceResults";
import { RunProgress } from "./RunProgress";

/**
 * Show one run's immutable policy snapshot and bounded audit history, never its payload.
 * @returns A read-only run inspector that remains current while work is running.
 */
export function RunDetailDialog({
    id,
    onClose,
}: {
    readonly id: string;
    readonly onClose: () => void;
}) {
    const query = useInfiniteQuery({
        queryKey: ["operations", "jobs", "detail", id],
        initialPageParam: undefined as string | undefined,
        queryFn: ({ pageParam, signal }) =>
            api.jobs.detail.query(
                { id, ...(pageParam ? { before: pageParam } : {}) },
                { signal }
            ),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        ...queryRefresh("progress"),
        refetchInterval: (current) => {
            const state = current.state.data?.pages[0]?.run.state;
            return !state || state === "queued" || state === "running"
                ? queryRefresh("progress").refetchInterval
                : false;
        },
        retry: false,
    });
    const run = query.data?.pages[0]?.run;
    const agentRun = query.data?.pages[0]?.agentRun;
    const events = query.data?.pages.flatMap((page) => page.events.map(jobEvent)) ?? [];
    const stale = query.isRefetchError;
    function runTime(time: string | null, pending: string) {
        if (time) return <Timestamp value={time} />;
        return stale ? "Unknown" : pending;
    }
    const pendingStart =
        run?.state === "queued" && run.attempt > 0 ? "Waiting to retry" : "Not started";
    return (
        <Inspector
            navigation={
                run && (
                    <AskMira
                        subject={{
                            kind: "job",
                            id: run.id,
                            name: run.label,
                            at: run.finishedAt ?? run.startedAt ?? run.createdAt,
                            status: stale ? "unknown" : run.state,
                        }}
                    />
                )
            }
            compactTitle="Job"
            icon={jobIcon(run?.action ?? "")}
            title={run?.label ?? "Run details"}
            titleAccessory={run && <JobStatus run={run} stale={stale} />}
            onClose={onClose}
        >
            <div className="space-y-4">
                {!query.isFetchNextPageError && (
                    <QueryStatus query={query} label="Loading run…" />
                )}
                {run && (
                    <>
                        <RunProgress run={run} stale={stale} />
                        <MaintenanceResults
                            succeeded={run.state === "succeeded"}
                            results={run.results}
                        />
                        <DetailSection
                            icon={Play}
                            title="Execution"
                            framed={false}
                            actions={
                                <RelatedLink
                                    detail={{
                                        kind: "logs",
                                        filters: {
                                            field: "jobId",
                                            value: run.id,
                                            range: "7d",
                                        },
                                    }}
                                    className="text-workspace-accent flex min-h-10 items-center gap-1.5 rounded px-1 text-sm font-medium hover:text-link-hover"
                                >
                                    <Logs aria-hidden="true" size={15} />
                                    View logs
                                </RelatedLink>
                            }
                        >
                            <DetailFacts
                                items={[
                                    {
                                        label: "Requested by",
                                        value: agentRun ? (
                                            <RelatedLink
                                                detail={{ kind: "agent", id: agentRun }}
                                                className="record-link inline-block"
                                            >
                                                Agent run
                                                <OpenArrow />
                                            </RelatedLink>
                                        ) : (
                                            formatJobActor(run.requestedBy)
                                        ),
                                    },
                                    {
                                        label: "Attempt",
                                        value: `${run.attempt} / ${run.attemptLimit}`,
                                    },
                                    {
                                        label: "Started",
                                        value: runTime(run.startedAt, pendingStart),
                                    },
                                    {
                                        label: "Finished",
                                        value: runTime(run.finishedAt, "Not finished"),
                                    },
                                ]}
                            />
                            <details className="group/policy rounded-xl border border-primary-700 bg-surface-card">
                                <summary className="flex min-h-11 cursor-pointer list-none items-center justify-between gap-2 rounded-xl px-3 py-2 text-sm font-medium text-primary-200 hover:bg-white/5 [&::-webkit-details-marker]:hidden">
                                    Run ID and policy
                                    <ChevronRight
                                        size={15}
                                        aria-hidden="true"
                                        className="shrink-0 group-open/policy:rotate-90 motion-safe:transition-transform"
                                    />
                                </summary>
                                <div className="p-3 pt-1">
                                    <DetailFacts
                                        layout="row"
                                        items={[
                                            { label: "Run ID", value: run.id },
                                            {
                                                label: "Queued",
                                                value: (
                                                    <Timestamp value={run.createdAt} />
                                                ),
                                            },
                                            {
                                                label: "Work size",
                                                value: run.resourceClass,
                                            },
                                            {
                                                label: "Timeout",
                                                value: `${run.timeoutMs / 1000} seconds`,
                                            },
                                            {
                                                label: "Safe to retry",
                                                value: run.retrySafe ? "Yes" : "No",
                                            },
                                        ]}
                                    />
                                </div>
                            </details>
                        </DetailSection>
                        <DetailSection icon={History} title="Run events" framed={false}>
                            {events.length === 0 && !query.hasNextPage ? (
                                <EmptyState message="No events recorded for this run." />
                            ) : (
                                <EventTimeline
                                    events={events}
                                    scroll={{
                                        label: "Run events",
                                        continuation: listContinuation(
                                            query,
                                            "Loading older events…",
                                            "next"
                                        ),
                                    }}
                                />
                            )}
                        </DetailSection>
                    </>
                )}
            </div>
        </Inspector>
    );
}
