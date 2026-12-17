import {
    EmptyState,
    formatDateTimeParts,
    LoadingState,
    readFailed,
    RetryNotice,
    ScrollList,
    Switch,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { ScrollText, X } from "lucide-react";
import { useDeferredValue, useRef, useState } from "react";
import * as v from "valibot";

import { api } from "../../api/client";
import { ViewSearch } from "../operator/ViewSearch";
import { LogBackToTop } from "./LogBackToTop";
import { LogFilters } from "./LogFilters";
import { logIdentifierLabels } from "./logIdentifierLabels";
import { LogLine } from "./LogLine";
import { type LogLocation, logLocation } from "./logLocation";
import { logQueryInput } from "./logQueryInput";
import { logSources } from "./logSources";
import { useLogFeed } from "./useLogFeed";

const bookmark = v.strictObject(logLocation.entries);

function feedStatus(live: boolean, reading: boolean, newRecords: boolean) {
    if (!live) return ["Paused", "bg-primary-500"] as const;
    if (newRecords) return ["New records", "bg-accent-400"] as const;
    if (reading) return ["History", "bg-primary-400"] as const;
    return ["Following", "bg-emerald-400"] as const;
}

/**
 * Read the collected, redacted logs of every host with server-built selections.
 * @returns A live feed that presents new records when the operator returns to the top.
 */
export function LogBrowser({
    location,
    onChange,
}: {
    readonly location: LogLocation;
    readonly onChange: (change: Partial<LogLocation>) => void;
}) {
    const [search, setSearch] = useState("");
    const savedFilters: Record<string, string> = {};
    for (const [key, value] of Object.entries(location)) {
        if (value !== undefined) savedFilters[key] = value;
    }
    const viewport = useRef<HTMLElement>(null);
    const input = logQueryInput(location, useDeferredValue(search));
    const sources = useQuery(logSources);
    const {
        rows,
        live,
        changeLive,
        pending,
        failure,
        continuation,
        updatedAt,
        reading,
        newRecords,
        setReadingPosition,
    } = useLogFeed(
        sources.data?.configured ?? false,
        ["operations", "logs", "query", input],
        (cursor, signal) =>
            api.logs.query.query({ ...input, ...(cursor ? { cursor } : {}) }, { signal })
    );
    if (!sources.isSuccess)
        return readFailed(sources) ? (
            <RetryNotice query={sources} />
        ) : (
            <LoadingState label="Loading log sources…" />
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
    const [status, marker] = feedStatus(live, reading, newRecords);
    return (
        <div className="@container/logs flex min-h-80 flex-1 flex-col overflow-hidden rounded-xl border border-primary-700 bg-surface-card">
            <div className="flex flex-wrap items-center gap-2 border-b border-primary-700 p-3">
                <ViewSearch
                    views={{
                        section: "logs",
                        criteria: {
                            value: savedFilters,
                            prepare: (fields, text) => {
                                const parsed = v.safeParse(bookmark, fields);
                                if (
                                    !parsed.success ||
                                    !!parsed.output.field !== !!parsed.output.value
                                )
                                    return;
                                return () => {
                                    setSearch(text);
                                    onChange({
                                        host: undefined,
                                        service: undefined,
                                        range: undefined,
                                        severity: undefined,
                                        field: undefined,
                                        value: undefined,
                                        ...parsed.output,
                                    });
                                };
                            },
                        },
                    }}
                    className="min-w-full flex-1 @min-[52rem]/logs:min-w-56"
                    label="Search logs"
                    clearLabel="Clear log search"
                    placeholder="Search logs…"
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
            <div className="flex min-h-11 flex-wrap items-center gap-x-2 gap-y-1.5 border-b border-primary-700 bg-surface-heading px-3 py-1.5 text-xs text-primary-400">
                {!pending && !failure && (
                    <output className="flex min-w-0 items-center gap-2">
                        <span
                            aria-hidden="true"
                            className={`size-2 shrink-0 rounded-full ${marker}`}
                        />
                        {status}
                    </output>
                )}
                {rows.length > 0 && (
                    <span className="hidden tabular-nums @min-[26rem]/logs:inline">
                        {loaded}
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
                <div className="ml-auto flex shrink-0 items-center gap-2">
                    {rows.length > 0 && (
                        <LogBackToTop viewport={viewport} visible={reading} />
                    )}
                    <Switch
                        className="w-auto shrink-0 items-center"
                        label="Live"
                        checked={live}
                        onChange={changeLive}
                    />
                </div>
            </div>
            {pending && (
                <div className="p-6">
                    <LoadingState label="Loading logs…" />
                </div>
            )}
            {failure && (
                <div className="p-3">
                    <RetryNotice query={failure} />
                </div>
            )}
            {!pending && !failure && rows.length === 0 && (
                <div className="p-3">
                    <EmptyState message="No matching records in this time range. Try a wider range or fewer filters." />
                </div>
            )}
            {rows.length > 0 && (
                <div className="min-h-0 flex-1">
                    <ScrollList
                        fill
                        viewportRef={viewport}
                        onScroll={(event) =>
                            setReadingPosition(event.currentTarget.scrollTop > 0)
                        }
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
