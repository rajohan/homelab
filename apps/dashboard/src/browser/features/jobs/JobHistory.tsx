import type { TableSort } from "@homelab/contracts/tableSort";
import {
    EmptyState,
    InventoryToolbar,
    listContinuation,
    queryRefresh,
    QueryStatus,
    SortControl,
    sortedListQuery,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { History, ListTodo } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";

import { api } from "../../api/client";
import { jobPage } from "../../api/tablePages";
import { DetailPanel } from "../../layout/DetailPanel";
import { useInspectorSelection } from "../../layout/useInspectorSelection";
import type { ViewOptions } from "../operator/savedViews";
import { ViewSearch } from "../operator/ViewSearch";
import { jobFields } from "./jobPresentation";
import { JobRunList } from "./JobRunList";

const emptyMessages = {
    active: "No queued or running jobs.",
    queued: "No queued jobs.",
    running: "No running jobs.",
    warnings: "No completed jobs with warnings.",
    all: "No runs yet.",
    recent: "No completed runs yet.",
    failures24h: "No failures or timeouts in the last 24 hours.",
    failures: "No failures or timeouts in retained history.",
};

const initialSort: TableSort = { id: "time", direction: "descending" };

/**
 * Reuse independently paginated run views for the queue, recent history and one job.
 * @returns A bounded history view with filters applied on the server before pagination.
 */
export function JobHistory({
    action,
    view = "recent",
    filter,
    embedded = false,
    saved,
}: {
    readonly action?: string;
    readonly view?: keyof typeof emptyMessages;
    readonly filter?: ReactNode;
    readonly embedded?: boolean;
    readonly saved?: ViewOptions["choices"];
}) {
    const [selected, setSelected] = useInspectorSelection<string>();
    const [sort, setSort] = useState(initialSort);
    const order = {
        sort,
        options: jobFields,
        onChange: setSort,
        initialSort,
    };
    const [search, setSearch] = useState("");
    const [needle, setNeedle] = useState("");
    // Avoid sending a retained-history search for every intermediate keystroke.
    useEffect(() => {
        const timer = globalThis.setTimeout(() => setNeedle(search.trim()), 210);
        return () => globalThis.clearTimeout(timer);
    }, [search]);
    const active = view === "active" || view === "running" || view === "queued";
    const query = useInfiniteQuery({
        ...sortedListQuery(["operations", "jobs", "history", action, view, needle], sort),
        queryFn: ({ pageParam, signal }) =>
            api.jobs.list.query(
                {
                    ...jobPage(pageParam, sort),
                    ...(action ? { action } : {}),
                    ...(needle ? { search: needle } : {}),
                    view,
                },
                { signal }
            ),
        ...queryRefresh("fast"),
        retry: false,
    });
    const rows = query.data?.pages.flatMap((page) => page.runs) ?? [];
    return (
        <>
            {!embedded && (
                <InventoryToolbar
                    title={active ? "Work queue" : "Job history"}
                    icon={active ? ListTodo : History}
                    filter={filter}
                    search={
                        <ViewSearch
                            views={{
                                section: active ? "queue" : "jobs",
                                applySearch(value) {
                                    setSearch(value);
                                    setNeedle(value.trim());
                                },
                                order,
                                ...(saved && { choices: saved }),
                            }}
                            label={active ? "Search work queue" : "Search job history"}
                            placeholder="Find a job…"
                            maxLength={120}
                            value={search}
                            onChange={setSearch}
                        />
                    }
                    order={<SortControl label="Job runs" {...order} />}
                />
            )}
            {rows.length === 0 && (
                <div className={embedded ? undefined : "p-4 sm:p-5"}>
                    <QueryStatus
                        query={query}
                        label="Loading jobs…"
                        source={active ? "Work queue" : "Job history"}
                    />
                    {query.isSuccess && (
                        <EmptyState
                            icon={active ? ListTodo : History}
                            message={needle ? "No matching jobs." : emptyMessages[view]}
                        />
                    )}
                </div>
            )}
            {rows.length > 0 && (
                <JobRunList
                    rows={rows}
                    selected={selected}
                    stale={query.isRefetchError}
                    sort={sort}
                    onSortChange={setSort}
                    onSelect={setSelected}
                    continuation={listContinuation(query, "Loading more runs…")}
                />
            )}
            {selected && (
                <DetailPanel
                    key={selected}
                    initial={{ kind: "job", id: selected }}
                    onClose={() => setSelected(undefined)}
                />
            )}
        </>
    );
}
