import type { CollectedLogQuery } from "@homelab/contracts/logs";
import {
    Badge,
    Button,
    Card,
    ErrorNotice,
    LoadingState,
    queryRefresh,
    ScrollList,
    SearchInput,
    Switch,
} from "@homelab/ui";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { useDeferredValue, useState } from "react";

import { api } from "../../api/client";
import { LogFilters } from "./LogFilters";
import { logIdentifierLabels } from "./logIdentifierLabels";
import { LogLine } from "./LogLine";
import type { LogLocation } from "./logLocation";
import { logQueryInput } from "./logQueryInput";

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
    const [live, setLive] = useState(true);
    const [generation, setGeneration] = useState(0);
    const search = useDeferredValue(location.q ?? "");
    const input = logQueryInput(location, search);
    const sources = useQuery({
        queryKey: ["operations", "logs", "sources"],
        queryFn: ({ signal }) => api.logs.sources.query({}, { signal }),
        staleTime: 300_000,
        retry: false,
    });
    const query = useInfiniteQuery({
        enabled: sources.data?.configured ?? false,
        queryKey: ["operations", "logs", "query", input, generation],
        initialPageParam: undefined as CollectedLogQuery["cursor"],
        queryFn: ({ pageParam, signal }) =>
            api.logs.query.query(
                { ...input, ...(pageParam ? { cursor: pageParam } : {}) },
                { signal }
            ),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        ...queryRefresh("fast"),
        refetchInterval: live ? 5000 : false,
        refetchOnWindowFocus: live,
        refetchOnReconnect: live,
        retry: false,
        gcTime: 60_000,
    });
    const rows = query.data?.pages.flatMap((page) => page.entries) ?? [];
    if (sources.isPending) return <LoadingState label="Loading log sources…" />;
    if (sources.isError) return <ErrorNotice error={sources.error} />;
    if (!sources.data.configured)
        return (
            <Card>
                <p className="text-sm text-primary-400">
                    Logs have not been configured. Set the read-only log endpoint for the
                    dashboard to read collected logs here.
                </p>
            </Card>
        );
    return (
        <div className="space-y-3">
            <LogFilters
                location={location}
                sources={sources.data.sources}
                onChange={onChange}
            />
            <SearchInput
                label="Search logs"
                clearLabel="Clear log search"
                placeholder="Find text in logs…"
                maxLength={160}
                value={location.q ?? ""}
                onChange={(value) => onChange({ q: value || undefined })}
            />
            <div className="flex flex-wrap items-center gap-3">
                <Switch
                    label="Live updates"
                    checked={live}
                    onChange={(enabled) => {
                        setLive(enabled);
                        if (enabled) setGeneration((value) => value + 1);
                    }}
                />
                {location.field && location.value && (
                    <>
                        <Badge tone="neutral">
                            {logIdentifierLabels[location.field]} {location.value}
                        </Badge>
                        <Button
                            variant="ghost"
                            onClick={() =>
                                onChange({ field: undefined, value: undefined })
                            }
                        >
                            Show all events
                        </Button>
                    </>
                )}
            </div>
            {query.isPending && <LoadingState label="Loading logs…" />}
            {query.isError && rows.length === 0 && <ErrorNotice error={query.error} />}
            {!query.isPending && !query.isError && rows.length === 0 && (
                <p className="text-sm text-primary-400">
                    No matching entries in this time range. Try a wider range or fewer
                    filters.
                </p>
            )}
            {rows.length > 0 && (
                <ScrollList
                    label="Collected logs"
                    className="max-h-[min(48rem,70dvh)] overflow-y-auto rounded-lg border border-primary-700 bg-primary-950"
                    itemClassName="border-b border-primary-700/70 pb-0"
                    rows={rows}
                    getKey={(entry) => entry.id}
                    renderItem={(entry) => (
                        <LogLine
                            entry={entry}
                            onSelect={(field, value) => onChange({ field, value })}
                        />
                    )}
                    continuation={{
                        hasMore: query.hasNextPage,
                        loading: query.isFetchingNextPage,
                        refreshing: query.isRefetching,
                        error: query.isError ? query.error : undefined,
                        loadingLabel: "Loading older logs…",
                        onLoadMore: () => {
                            setLive(false);
                            void (query.isRefetchError
                                ? query.refetch()
                                : query.fetchNextPage());
                        },
                    }}
                />
            )}
        </div>
    );
}
