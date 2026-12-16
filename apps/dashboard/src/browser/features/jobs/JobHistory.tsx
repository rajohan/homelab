import type { TableSort } from "@homelab/contracts/tableSort";
import {
    EmptyState,
    listContinuation,
    queryRefresh,
    QueryStatus,
    SectionPanel,
    sortedListQuery,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { History, ListTodo } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { jobPage } from "../../api/tablePages";
import { DetailPanel } from "../../layout/DetailPanel";
import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { JobRunList } from "./JobRunList";

const emptyMessages = {
    active: "No queued or running jobs.",
    all: "No runs yet.",
    recent: "No completed runs yet.",
    failures24h: "No failures or timeouts in the last 24 hours.",
    failures: "No failures or timeouts in retained history.",
};

/**
 * Reuse independently paginated run views for the queue, recent history and one job.
 * @returns A bounded history view with filters applied on the server before pagination.
 */
export function JobHistory({
    action,
    view = "recent",
    title = "Job history",
    embedded = false,
}: {
    readonly action?: string;
    readonly view?: "all" | "active" | "recent" | "failures" | "failures24h";
    readonly title?: string;
    readonly embedded?: boolean;
}) {
    const [selected, setSelected] = useInspectorSelection<string>();
    const [sort, setSort] = useState<TableSort | null>(null);
    const query = useInfiniteQuery({
        ...sortedListQuery(["operations", "jobs", "history", action, view], sort),
        queryFn: ({ pageParam, signal }) =>
            api.jobs.list.query(
                {
                    ...jobPage(pageParam, sort),
                    ...(action ? { action } : {}),
                    view,
                },
                { signal }
            ),
        ...queryRefresh("fast"),
        retry: false,
    });
    const rows = query.data?.pages.flatMap((page) => page.runs) ?? [];
    const content = (
        <>
            {rows.length === 0 && <QueryStatus query={query} label="Loading jobs…" />}
            {rows.length > 0 && (
                <JobRunList
                    rows={rows}
                    stale={query.isRefetchError}
                    sort={sort}
                    onSortChange={setSort}
                    onSelect={setSelected}
                    continuation={listContinuation(query, "Loading more runs…")}
                />
            )}
            {!query.isPending && !query.isError && rows.length === 0 && (
                <EmptyState message={emptyMessages[view]} />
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
    return embedded ? (
        <section className="space-y-4">{content}</section>
    ) : (
        <SectionPanel
            listSort
            title={title}
            icon={view === "active" ? ListTodo : History}
        >
            {content}
        </SectionPanel>
    );
}
