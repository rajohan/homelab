import type { MiraAgent, MiraModel, MiraRun } from "@homelab/contracts/mira";
import { EmptyState, InfiniteScrollTrigger, QueryStatus, RetryNotice } from "@homelab/ui";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { useRef, useState } from "react";

import { api } from "../../api/client";
import { assignmentGroups } from "./assignmentGroups";
import { AssignmentItem, type AssignmentRow } from "./AssignmentItem";

const working = (row: AssignmentRow) =>
    row.state === "queued" ||
    row.state === "running" ||
    row.flow?.state === "reviewing" ||
    row.flow?.state === "working";

const empty = {
    All: "Nothing delegated in this conversation yet.",
    Active: "No active assignments.",
    Issues: "No issues reported.",
};
type Filter = keyof typeof empty;

function parents(row: AssignmentRow, byId: ReadonlyMap<string, AssignmentRow>) {
    const path: string[] = [];
    let child = row;
    for (let level = 0; level < byId.size; level++) {
        const parent = byId.get(child.askedIn);
        if (!parent) break;
        if (child.requestedBy) path.unshift(child.requestedBy);
        path.unshift(parent.agent);
        child = parent;
    }
    return path.join(" › ");
}

/** Show the work a conversation delegated to agents and helpers, with the work that work
 * delegated in turn, while it runs and after.
 * @param props.conversationId The conversation that delegated the work.
 * @param props.active Whether the conversation has a turn under way.
 * @param props.runId The latest turn, including turns completed between reads.
 * @param props.agents - The chat's current specialist directory.
 * @param props.models The parent chat's current catalog.
 * @returns The content of the Assignments pane.
 */
export function AssignmentPanel({
    conversationId,
    active,
    runId,
    currentFlows,
    onDiscuss,
    models,
    agents,
}: {
    readonly runId: string | undefined;
    readonly currentFlows: MiraRun["flows"];
    readonly onDiscuss: ((id: string) => void) | undefined;
    readonly agents: readonly MiraAgent[] | undefined;
    readonly models: readonly MiraModel[];
    readonly conversationId: string;
    readonly active: boolean;
}) {
    const viewport = useRef<HTMLDivElement>(null);
    const [filter, setFilter] = useState<Filter>("All");
    const query = useQuery({
        queryKey: ["operations", "mira", "assignments", conversationId],
        queryFn: async ({ signal }) => ({
            ...(await api.mira.agents.assignments.query(
                { id: conversationId, summariesOnly: true },
                { signal }
            )),
            runId,
            active,
        }),
        // Keep disclosures mounted across turns and read once more after a turn ends.
        refetchInterval: (current) => {
            const observed = current.state.data;
            if (observed && (observed.runId !== runId || observed.active !== active))
                return 1000;
            return active || observed?.rows.some(working) ? 3000 : false;
        },
    });
    // Only the live page polls. It also contains active assignments that
    // would otherwise fall outside the page while a sibling is working.
    const cursor = query.data?.nextCursor ?? undefined;
    const latest = query.data?.rows ?? [];
    const visible = new Set(latest.map((row) => row.conversationId));
    const older = useInfiniteQuery({
        queryKey: ["operations", "mira", "assignment-history", conversationId, cursor],
        initialPageParam: cursor,
        queryFn: ({ pageParam, signal }) =>
            api.mira.agents.assignments.query(
                { id: conversationId, before: pageParam, summariesOnly: true },
                { signal }
            ),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        // A pinned worker can also be on an already loaded history page.
        // Refresh that history once the live response stops carrying it.
        // Otherwise its old Running state outlives the actual work.
        enabled: (history) =>
            query.isSuccess &&
            !!history.state.data?.pages.some((page) =>
                page.rows.some((row) => working(row) && !visible.has(row.conversationId))
            ),
    });
    const incomplete = !!cursor && (!older.data || older.hasNextPage);
    const modelNames = new Map(models.map((model) => [model.model, model.displayName]));
    const nested = new Map<string, AssignmentRow[]>();
    const rows = assignmentGroups(
        latest,
        older.data?.pages.flatMap((page) => page.rows) ?? []
    );
    const byId = new Map<string, AssignmentRow>();
    const groups: Record<Filter, readonly AssignmentRow[]> = {
        All: rows,
        Active: rows.filter((row) => working(row)),
        Issues: rows.filter((row) => !working(row) && row.state !== "completed"),
    };
    const view = rows.length < 2 ? "All" : filter;
    // Filter across the entire tree. Keep each match's lineage without repeating its children.
    for (const row of rows) {
        if (view !== "All") {
            byId.set(row.conversationId, row);
            continue;
        }
        const siblings = nested.get(row.askedIn);
        if (siblings) siblings.push(row);
        else nested.set(row.askedIn, [row]);
    }
    const given = view === "All" ? (nested.get(conversationId) ?? []) : groups[view];
    return (
        <div className="flex min-h-0 flex-1 flex-col">
            {rows.length > 1 && (
                <div className="mx-auto w-full max-w-176 p-3 sm:p-4">
                    <fieldset
                        aria-label="Filter assignments"
                        className="grid min-w-0 grid-cols-3 gap-1 rounded-xl border border-white/8 bg-black/35 p-1"
                    >
                        {(Object.keys(groups) as Filter[]).map((name) => (
                            <button
                                key={name}
                                type="button"
                                aria-pressed={filter === name}
                                onClick={() => setFilter(name)}
                                className="flex min-h-9 cursor-pointer flex-wrap items-center justify-center gap-x-1.5 rounded-lg p-1 text-xs font-medium text-primary-400 transition-colors hover:text-white focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 aria-pressed:bg-white/10 aria-pressed:text-white pointer-coarse:min-h-11"
                            >
                                {name}
                                <span
                                    className={
                                        name === "Issues" && groups.Issues.length > 0
                                            ? "text-amber-300 tabular-nums"
                                            : "tabular-nums"
                                    }
                                >
                                    {groups[name].length}
                                    {incomplete && name !== "Active" && (
                                        <span aria-label=" or more">+</span>
                                    )}
                                </span>
                            </button>
                        ))}
                    </fieldset>
                </div>
            )}
            <div
                key={view}
                ref={viewport}
                data-ui="list-body"
                className="relative min-h-0 flex-1 space-y-3 overflow-y-auto overscroll-contain px-3 pb-3 first:pt-3 sm:px-4 sm:pb-4 sm:first:pt-4"
            >
                <QueryStatus query={query} label="Loading delegated work…" />
                {older.isRefetchError && (
                    <RetryNotice query={older} source="Assignment history" />
                )}
                {query.isSuccess &&
                    given.length === 0 &&
                    (view === "Active" || !incomplete) && (
                        <EmptyState message={empty[view]} />
                    )}
                {given.length > 0 && (
                    <ul
                        aria-label="Work delegated from this conversation"
                        className="mx-auto grid w-full max-w-2xl min-w-0 gap-3"
                    >
                        {given.map((row) => (
                            <AssignmentItem
                                key={row.conversationId}
                                source={parents(row, byId)}
                                row={row}
                                conversationId={conversationId}
                                onDiscuss={
                                    currentFlows?.some((f) => f.id === row.flow?.id)
                                        ? onDiscuss
                                        : undefined
                                }
                                modelNames={modelNames}
                                nested={nested}
                                agents={agents}
                            />
                        ))}
                    </ul>
                )}
                {cursor && view !== "Active" && (
                    <InfiniteScrollTrigger
                        rootRef={viewport}
                        itemCount={older.data?.pages.length ?? 0}
                        hasMore={incomplete && !older.isRefetchError}
                        loading={older.isFetching}
                        loadingLabel="Loading earlier assignments…"
                        error={older.isFetchNextPageError ? older.error : undefined}
                        onLoadMore={() =>
                            void older.fetchNextPage({ cancelRefetch: false })
                        }
                    />
                )}
            </div>
        </div>
    );
}
