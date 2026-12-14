import { Button, DetailSection, ErrorNotice, LoadingState } from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Play, Workflow } from "lucide-react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { MiraRunTable } from "./MiraRunTable";

/**
 * Present task-scoped runs and explicit execution controls using the shared run table.
 * @returns Independently refreshed execution history and explicit run controls.
 */
export function TaskExecution({
    id,
    version,
    canStart,
    onStart,
}: {
    readonly id: string;
    readonly version: number | undefined;
    readonly canStart: boolean;
    readonly onStart: () => void;
}) {
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "task", id, "execution"],
        initialPageParam: undefined as string | undefined,
        queryFn: ({ pageParam }) =>
            api.mira.tasks.execution.query({
                id,
                ...(pageParam ? { before: pageParam } : {}),
            }),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        refetchInterval: 5000,
    });
    const stop = useOperation((runId: string) =>
        api.mira.runs.cancel.mutate({ id: runId })
    );
    const rows = query.data?.pages.flatMap((page) => page.rows) ?? [];
    // The task and its run history can refresh in either order.
    const current = version !== undefined && query.data?.pages[0]?.version === version;
    const startLabel = rows.length > 0 ? "Continue work" : "Start work";
    const active = rows.some((run) => ["queued", "running"].includes(run.state));
    return (
        <DetailSection
            icon={Workflow}
            title="Work"
            actions={
                query.isSuccess && canStart && !active ? (
                    <Button icon={Play} disabled={!current} onClick={onStart}>
                        {startLabel}
                    </Button>
                ) : undefined
            }
        >
            {query.isPending && <LoadingState label="Loading task runs…" />}
            {(query.error || stop.error) && (
                <ErrorNotice error={query.error ?? stop.error} />
            )}
            {rows.length > 0 && (
                <MiraRunTable
                    rows={rows}
                    onStop={(runId) => stop.mutate(runId)}
                    stoppingId={stop.isPending ? stop.variables : undefined}
                    continuation={{
                        hasMore: query.hasNextPage,
                        loading: query.isFetchingNextPage,
                        refreshing: query.isRefetching,
                        error: query.isError ? query.error : undefined,
                        loadingLabel: "Loading older task runs…",
                        onLoadMore: () =>
                            void (query.isRefetchError
                                ? query.refetch()
                                : query.fetchNextPage()),
                    }}
                />
            )}
            {!query.isPending && !query.isError && rows.length === 0 && (
                <p className="text-sm text-primary-400">
                    No work has been started for this task.
                </p>
            )}
        </DetailSection>
    );
}
