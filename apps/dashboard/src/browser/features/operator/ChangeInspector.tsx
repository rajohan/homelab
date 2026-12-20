import {
    EmptyState,
    Inspector,
    listContinuation,
    QueryStatus,
    ScrollList,
    Select,
    Timestamp,
} from "@homelab/ui";
import { CalendarRange, History, ListFilter } from "lucide-react";
import { useDeferredValue, useState } from "react";

import { ChangeRow } from "./ChangeRow";
import { choice } from "./savedViews";
import { type ChangeCategory, lookback, useChangeFeed } from "./useChangeFeed";
import { ViewSearch } from "./ViewSearch";

const categories = [
    { value: "all", label: "All changes" },
    { value: "automated", label: "Automatic work" },
    { value: "incidents", label: "Incidents" },
    { value: "agents", label: "Agents" },
    { value: "jobs", label: "Jobs" },
    { value: "settings", label: "Settings" },
    { value: "issues", label: "Issues" },
] as const;

/** Browse the recorded timeline independently of the compact, refreshing overview.
 * @param props - The visit boundary and return action for the existing dashboard.
 * @returns Paged activity with owner-scoped links to details. */
export function ChangeInspector({
    since,
    known,
    onClose,
}: {
    readonly since: string;
    readonly known: boolean;
    readonly onClose: () => void;
}) {
    const [days, setDays] = useState(known ? "visit" : "1");
    const [filter, setFilter] = useState<ChangeCategory>("all");
    const [search, setSearch] = useState("");
    const term = useDeferredValue(search.trim());
    const [periods] = useState(() => [
        ...(known ? [{ value: "visit", label: "Since last visit", start: since }] : []),
        { value: "1", label: "Last 24 hours", start: lookback(1) },
        { value: "7", label: "Last 7 days", start: lookback(7) },
        { value: "30", label: "Last 30 days", start: lookback(30) },
    ]);
    const start = periods.find((opt) => opt.value === days)?.start ?? since;
    const { query, rows } = useChangeFeed(start, filter, term);
    return (
        <Inspector
            title="Change history"
            icon={History}
            onClose={onClose}
            returnTo="overview"
        >
            <div className="@container/history flex min-w-0 flex-col gap-3">
                <ViewSearch
                    views={{
                        section: "changes",
                        choices: {
                            days: choice(
                                days,
                                periods.map((item) => item.value),
                                setDays
                            ),
                            category: choice(
                                filter,
                                categories.map((item) => item.value),
                                setFilter
                            ),
                        },
                    }}
                    label="Search changes"
                    value={search}
                    maxLength={120}
                    onChange={setSearch}
                    placeholder="Search changes…"
                />
                <div className="grid gap-2 @min-[22rem]/history:grid-cols-2">
                    <Select
                        compact
                        icon={CalendarRange}
                        label="Activity period"
                        value={days}
                        options={periods}
                        onChange={setDays}
                    />
                    <Select
                        compact
                        icon={ListFilter}
                        label="Activity category"
                        value={filter}
                        options={categories}
                        onChange={setFilter}
                    />
                </div>
                {query.data && (
                    <span className="text-xs text-primary-400">
                        Since <Timestamp value={query.data.pages[0]?.since ?? start} />
                    </span>
                )}
                {/* The inspector owns this viewport, including keyboard and cursor paging. */}
                {rows.length > 0 ? (
                    <ScrollList
                        key={JSON.stringify([start, filter, term])}
                        label="Change history records"
                        itemClassName="border-t border-primary-700 pb-0 data-[index=0]:border-t-0"
                        framed
                        rows={rows}
                        getKey={(row) => row.kind + row.id}
                        renderItem={(row) => <ChangeRow row={row} />}
                        continuation={listContinuation(query, "Loading earlier changes…")}
                    />
                ) : (
                    <>
                        <QueryStatus query={query} label="Loading changes…" />
                        {query.isSuccess && (
                            <EmptyState message="No recorded changes match these filters." />
                        )}
                    </>
                )}
            </div>
        </Inspector>
    );
}
