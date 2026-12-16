import {
    Button,
    DetailSection,
    EmptyState,
    listContinuation,
    QueryStatus,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Play, Workflow } from "lucide-react";
import type { ReactNode } from "react";

import { api } from "../../api/client";
import { MiraRunList } from "./MiraRunList";

/**
 * Present task-scoped runs and explicit execution controls using the shared run list.
 * @returns Independently refreshed execution history and explicit run controls.
 */
export function TaskExecution({
    id,
    version,
    canStart,
    onStart,
    link,
}: {
    readonly id: string;
    readonly version: number | undefined;
    readonly canStart: boolean;
    readonly link: ReactNode;
    readonly onStart: () => void;
}) {
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "task", id, "execution"],
        initialPageParam: undefined as string | undefined,
        queryFn: ({ pageParam, signal }) =>
            api.mira.tasks.execution.query(
                {
                    id,
                    ...(pageParam ? { before: pageParam } : {}),
                },
                { signal }
            ),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        refetchInterval: 5000,
    });
    const rows = query.data?.pages.flatMap((page) => page.rows) ?? [];
    // The task and its run history can refresh in either order.
    const current = version !== undefined && query.data?.pages[0]?.version === version;
    const { action, iconOnly, short } =
        rows.length > 0
            ? {
                  action: "Continue",
                  iconOnly: "@max-[9.5rem]/task-actions:sr-only",
                  short: "@max-[15rem]/task-actions:hidden",
              }
            : {
                  action: "Start",
                  iconOnly: "@max-[8rem]/task-actions:sr-only",
                  short: "@max-[13rem]/task-actions:hidden",
              };
    const active = rows.some((run) => ["queued", "running"].includes(run.state));
    return (
        <DetailSection
            icon={Workflow}
            title="Work"
            actions={
                <div className="@container/task-actions flex min-w-0 flex-1 flex-wrap items-center justify-end gap-2 empty:hidden">
                    {link}
                    {query.isSuccess && canStart && !active && (
                        <Button
                            size="sm"
                            icon={Play}
                            title={`${action} work`}
                            aria-label={`${action} work`}
                            disabled={!current}
                            onClick={onStart}
                            className="min-w-11 @max-[16rem]/task-actions:gap-1.5 @max-[16rem]/task-actions:px-2"
                        >
                            <span className={link ? iconOnly : undefined}>
                                {action}
                                <span className={short}> work</span>
                            </span>
                        </Button>
                    )}
                </div>
            }
        >
            {rows.length === 0 && (
                <QueryStatus query={query} label="Loading task runs…" />
            )}
            {rows.length > 0 && (
                <MiraRunList
                    stale={query.isRefetchError}
                    rows={rows}
                    embedded
                    continuation={listContinuation(query, "Loading older task runs…")}
                />
            )}
            {!query.isPending && !query.isError && rows.length === 0 && (
                <EmptyState message="No work has been started for this task." />
            )}
        </DetailSection>
    );
}
