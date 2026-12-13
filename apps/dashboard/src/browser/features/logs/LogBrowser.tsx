import {
    EmptyState,
    formatDateTimeParts,
    LoadingState,
    ScrollList,
    SearchInput,
    Switch,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { ScrollText, X } from "lucide-react";
import { useDeferredValue, useState } from "react";

import { api } from "../../api/client";
import { LogFilters } from "./LogFilters";
import { logIdentifierLabels } from "./logIdentifierLabels";
import { LogLine } from "./LogLine";
import type { LogLocation } from "./logLocation";
import { logQueryInput } from "./logQueryInput";
import { LogReadError } from "./LogReadError";
import { useLogFeed } from "./useLogFeed";

/**
 * Read the collected, redacted logs of every host with server-built selections.
 * @returns A live first page; loading older records pauses refresh to preserve reading position.
 */
export function LogBrowser({
    location,
    onChange,
}: {
    readonly location: LogLocation;
    readonly onChange: (change: Partial<LogLocation>) => void;
}) {
    const [search, setSearch] = useState("");
    const input = logQueryInput(location, useDeferredValue(search));
    const sources = useQuery({
        queryKey: ["operations", "logs", "sources"],
        queryFn: ({ signal }) => api.logs.sources.query({}, { signal }),
        staleTime: 300_000,
        retry: false,
    });
    const { rows, live, changeLive, pending, failure, continuation, updatedAt } =
        useLogFeed(
            sources.data?.configured ?? false,
            ["operations", "logs", "query", input],
            (cursor, signal) =>
                api.logs.query.query(
                    { ...input, ...(cursor ? { cursor } : {}) },
                    { signal }
                )
        );
    if (sources.isPending) return <LoadingState label="Loading log sources…" />;
    if (sources.isError)
        return (
            <LogReadError
                error={sources.error}
                busy={sources.isFetching}
                retry={() => void sources.refetch({ cancelRefetch: false })}
            />
        );
    if (!sources.data.configured)
        return (
            <EmptyState
                icon={ScrollText}
                title="Logs not configured"
                description="Set the read-only log endpoint to view redacted logs."
            />
        );
    // Records from the day of the last read show the time alone.
    const today = formatDateTimeParts(updatedAt)[0];
    const loaded = `${rows.length.toLocaleString()} ${rows.length === 1 ? "record" : "records"}`;
    return (
        <div className="@container/logs flex min-h-80 flex-1 flex-col overflow-hidden rounded-xl border border-primary-700 bg-surface-card">
            <div className="flex flex-wrap items-center gap-2 border-b border-primary-700 p-3">
                <SearchInput
                    className="min-w-full flex-1 @min-[52rem]/logs:min-w-56"
                    label="Search logs"
                    clearLabel="Clear log search"
                    placeholder="Search redacted logs…"
                    maxLength={160}
                    value={search}
                    onChange={setSearch}
                />
                <LogFilters
                    location={location}
                    sources={sources.data.sources}
                    onChange={onChange}
                />
            </div>
            <div className="flex min-h-11 flex-wrap items-center gap-x-3 gap-y-1.5 border-b border-primary-700 bg-surface-heading px-3 py-1.5 text-xs text-primary-400">
                {!pending && !failure && (
                    <span className="flex min-w-0 items-center gap-2">
                        <span
                            aria-hidden="true"
                            className={
                                live
                                    ? "size-2 rounded-full bg-emerald-400"
                                    : "size-2 rounded-full bg-primary-500"
                            }
                        />
                        {live ? "Following new records" : "Paused"}
                    </span>
                )}
                {rows.length > 0 && (
                    <span className="hidden tabular-nums @min-[26rem]/logs:inline">
                        {continuation.hasMore ? `Newest ${loaded}` : loaded}
                    </span>
                )}
                {location.field && location.value && (
                    <span className="order-last inline-flex max-w-full items-center gap-1 rounded bg-accent-500/10 py-0.5 pr-0.5 pl-2 text-accent-200 @min-[52rem]/logs:order-0">
                        <span className="truncate">
                            {logIdentifierLabels[location.field]}{" "}
                            <span className="font-mono">{location.value}</span>
                        </span>
                        <button
                            type="button"
                            aria-label="Show all events"
                            onClick={() =>
                                onChange({ field: undefined, value: undefined })
                            }
                            className="cursor-pointer rounded p-0.5 hover:bg-accent-500/20 focus-visible:outline-2 focus-visible:outline-accent-300"
                        >
                            <X size={14} aria-hidden="true" />
                        </button>
                    </span>
                )}
                <Switch
                    className="ml-auto w-auto shrink-0 items-center"
                    label="Live"
                    checked={live}
                    onChange={changeLive}
                />
            </div>
            {pending && (
                <div className="p-6">
                    <LoadingState label="Loading logs…" />
                </div>
            )}
            {failure && (
                <div className="p-3">
                    <LogReadError {...failure} />
                </div>
            )}
            {!pending && !failure && rows.length === 0 && (
                <p className="px-3 py-10 text-center text-sm text-primary-400">
                    No matching records in this time range. Try a wider range or fewer
                    filters.
                </p>
            )}
            {rows.length > 0 && (
                <div className="min-h-0 flex-1">
                    <ScrollList
                        fill
                        label="Collected logs"
                        className="overflow-y-auto rounded-none"
                        itemClassName="border-b border-primary-700/60 pb-0"
                        rows={rows}
                        getKey={(entry) => entry.id}
                        renderItem={(entry) => (
                            <LogLine
                                entry={entry}
                                today={today}
                                onSelect={(field, value) => onChange({ field, value })}
                                onSource={(host, service) => onChange({ host, service })}
                            />
                        )}
                        continuation={continuation}
                    />
                </div>
            )}
        </div>
    );
}
