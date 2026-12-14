import type { TableSort } from "@homelab/contracts/tableSort";
import {
    EmptyState,
    ErrorNotice,
    listContinuation,
    LoadingState,
    queryRefresh,
    SectionPanel,
    Select,
    sortedListQuery,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { History, ListTodo } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { jobPage } from "../../api/tablePages";
import { JobRunTable } from "./JobRunTable";
import { RunDetailDialog } from "./RunDetailDialog";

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
    onHistoryChange,
}: {
    readonly action?: string;
    readonly view?: "all" | "active" | "recent" | "failures" | "failures24h";
    readonly onHistoryChange?: (view: "recent" | "failures" | "failures24h") => void;
    readonly title?: string;
    readonly embedded?: boolean;
}) {
    const [selected, setSelected] = useState<string>();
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
    const filter = onHistoryChange && view !== "active" && view !== "all" && (
        <div className="w-full @min-[35rem]/section-header:w-64">
            <Select
                label="Job history filter"
                value={view}
                options={[
                    { value: "recent", label: "All completed runs" },
                    {
                        value: "failures24h",
                        label: "Failures and timeouts · 24h",
                    },
                    { value: "failures", label: "All failures and timeouts" },
                ]}
                onChange={onHistoryChange}
            />
        </div>
    );
    const content = (
        <>
            {query.isPending && <LoadingState label="Loading jobs…" />}
            {query.isError && rows.length === 0 && <ErrorNotice error={query.error} />}
            {rows.length > 0 && (
                <JobRunTable
                    rows={rows}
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
                <RunDetailDialog id={selected} onClose={() => setSelected(undefined)} />
            )}
        </>
    );
    return embedded ? (
        <section className="space-y-4">
            {filter}
            {content}
        </section>
    ) : (
        <SectionPanel
            tableSort
            title={title}
            icon={view === "active" ? ListTodo : History}
            actions={filter}
            {...(view === "active" ? { description: "Includes pending retries." } : {})}
        >
            {content}
        </SectionPanel>
    );
}
