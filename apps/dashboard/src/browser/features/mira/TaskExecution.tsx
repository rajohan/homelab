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
    const startLabel = rows.length > 0 ? "Continue work" : "Start work";
    const active = rows.some((run) => ["queued", "running"].includes(run.state));
    return (
        <DetailSection
            icon={Workflow}
            title="Work"
            actions={
                <div className="flex min-w-0 flex-wrap justify-end gap-2 empty:hidden">
                    {link}
                    {query.isSuccess && canStart && !active && (
                        <Button icon={Play} disabled={!current} onClick={onStart}>
                            {startLabel}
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
