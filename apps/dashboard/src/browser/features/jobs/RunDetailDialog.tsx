import {
    DetailFacts,
    DetailSection,
    ErrorNotice,
    formatDateTime,
    LoadingState,
    Modal,
    queryRefresh,
    ScrollList,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { History, Play } from "lucide-react";

import { api } from "../../api/client";
import { formatJobActor } from "./jobPresentation";
import { JobStatus } from "./JobStatus";
import { MaintenanceResults } from "./MaintenanceResults";
import { RunEvent } from "./RunEvent";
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
    const pendingStart =
        run?.state === "queued" && run.attempt > 0 ? "Waiting to retry" : "Not started";
    return (
        <Modal
            title={run?.label ?? "Run details"}
            titleAccessory={run && <JobStatus run={run} />}
            keepTitleAccessoryInline
            size="detail"
            onClose={onClose}
        >
            <div className="space-y-4">
                {query.isPending && <LoadingState label="Loading run…" />}
                {query.isError && !query.isFetchNextPageError && (
                    <ErrorNotice error={query.error} />
                )}
                {run && (
                    <>
                        <RunProgress run={run} />
                        <MaintenanceResults
                            succeeded={run.state === "succeeded"}
                            results={run.results}
                        />
                        <DetailSection icon={Play} title="Execution">
                            <DetailFacts
                                items={[
                                    { label: "Run ID", value: run.id },
                                    {
                                        label: "Logs",
                                        value: (
                                            <Link
                                                to="/logs"
                                                search={{
                                                    field: "jobId",
                                                    value: run.id,
                                                    range: "7d",
                                                }}
                                                className="text-workspace-accent rounded font-medium hover:underline"
                                            >
                                                Show log lines for this run
                                            </Link>
                                        ),
                                    },
                                    {
                                        label: "Requested by",
                                        value: formatJobActor(run.requestedBy),
                                    },
                                    { label: "Work size", value: run.resourceClass },
                                    {
                                        label: "Attempt",
                                        value: `${run.attempt} / ${run.attemptLimit}`,
                                    },
                                    {
                                        label: "Timeout",
                                        value: `${run.timeoutMs / 1000} seconds`,
                                    },
                                    {
                                        label: "Safe to retry",
                                        value: run.retrySafe ? "Yes" : "No",
                                    },
                                    {
                                        label: "Queued",
                                        value: formatDateTime(run.createdAt),
                                    },
                                    {
                                        label: "Started",
                                        value: run.startedAt
                                            ? formatDateTime(run.startedAt)
                                            : pendingStart,
                                    },
                                    {
                                        label: "Finished",
                                        value: run.finishedAt
                                            ? formatDateTime(run.finishedAt)
                                            : "Not finished",
                                    },
                                ]}
                            />
                        </DetailSection>

                        <DetailSection icon={History} title="Run events">
                            <ScrollList
                                label="Run events"
                                className="space-y-3 text-sm"
                                rows={
                                    query.data?.pages.flatMap((page) => page.events) ?? []
                                }
                                getKey={(event) => event.id}
                                continuation={{
                                    hasMore: query.hasNextPage,
                                    loading: query.isFetchingNextPage,
                                    refreshing: query.isRefetching,
                                    error: query.isFetchNextPageError
                                        ? query.error
                                        : undefined,
                                    loadingLabel: "Loading older events…",
                                    onLoadMore: () =>
                                        void (query.isRefetchError
                                            ? query.refetch()
                                            : query.fetchNextPage()),
                                }}
                                renderItem={(event) => <RunEvent event={event} />}
                            />
                        </DetailSection>
                    </>
                )}
            </div>
        </Modal>
    );
}
