import type { SecurityStatus } from "@homelab/contracts/security";
import {
    EmptyState,
    formatDateTimeParts,
    IconButton,
    InventoryToolbar,
    listContinuation,
    Notice,
    QueryStatus,
    ScrollList,
    SearchInput,
} from "@homelab/ui";
import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query";
import { Globe, RefreshCw, X } from "lucide-react";
import { useEffect, useState } from "react";

import { api } from "../../api/client";
import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { SecurityDetail } from "./SecurityDetail";
import { SecurityLine } from "./SecurityLine";
import { requestRow } from "./securityRows";

export type RequestLoader = typeof api.security.requests.query;

/** Inspect one chart hour. Only an explicit refresh replaces pages under the reader.
 * @param props - The selected hour and filter, counters, focus prefix, optional preview source and dismissal action.
 * @returns A searchable request list and the selected request in the shared inspector.
 */
export function SecurityRequests({
    hour,
    refusedOnly,
    triggerPrefix,
    traffic,
    load = api.security.requests.query,
    onClose,
}: {
    readonly hour: number;
    readonly refusedOnly: boolean;
    readonly triggerPrefix: string;
    readonly traffic: SecurityStatus["traffic"];
    readonly load?: RequestLoader | undefined;
    readonly onClose: () => void;
}) {
    const [selection, select] = useInspectorSelection<string>();
    const [search, setSearch] = useState("");
    const [term, setTerm] = useState("");
    useEffect(() => {
        const timer = setTimeout(() => setTerm(search.trim()), 300);
        return () => clearTimeout(timer);
    }, [search]);

    const client = useQueryClient();
    const key = ["edge-requests", hour, refusedOnly, term];
    const slot = traffic.hours.find((row) => Date.parse(row.hour) === hour);
    const count = slot && refusedOnly ? slot.rejected + slot.listed : slot?.requests;
    const query = useInfiniteQuery({
        queryKey: key,
        gcTime: 0,
        staleTime: Infinity,
        retry: false,
        initialPageParam: undefined as string | undefined,
        queryFn: async ({ signal, pageParam }) => ({
            count,
            ...(await load(
                {
                    hour: new Date(hour).toISOString(),
                    refused: refusedOnly,
                    search: term || undefined,
                    before: pageParam,
                },
                { signal }
            )),
        }),
        getNextPageParam: (page) => page.next,
    });
    const pages = query.data?.pages;
    const entries = pages?.flatMap((page) => page.entries) ?? [];
    const selected = entries.find((entry) => entry.id === selection);
    const expected = pages?.[0]?.count;
    const newer = expected !== undefined && count !== undefined && count > expected;
    const partial = pages?.some((page) => page.incomplete);
    // Traffic that began before the first recorded hour can be counted later.
    // Only compare a complete, unfiltered list with the original chart count.
    const fewer = !term && !query.hasNextPage && entries.length < (expected ?? 0);
    const title =
        (refusedOnly ? "Refused" : "Requests") +
        " · " +
        formatDateTimeParts(hour)[1].slice(0, 5);
    const empty = refusedOnly
        ? "No requests refused this hour."
        : "No requests in this hour.";
    const prefix = triggerPrefix + "-request";
    return (
        <>
            <InventoryToolbar
                icon={Globe}
                title={title}
                primary={
                    <div className="flex items-center gap-1">
                        <IconButton
                            label={newer ? "Show new requests" : "Refresh requests"}
                            icon={RefreshCw}
                            className={newer ? "text-accent-300" : ""}
                            disabled={query.isFetching}
                            onClick={() => {
                                select(undefined);
                                void client.resetQueries({ queryKey: key, exact: true });
                            }}
                        />
                        <IconButton label="Close requests" icon={X} onClick={onClose} />
                    </div>
                }
                search={
                    <SearchInput
                        label="Search this hour by client IP, host, method or HTTP status"
                        placeholder="IP, host, method, status"
                        clearLabel="Clear request search"
                        maxLength={64}
                        value={search}
                        onChange={(value) => {
                            select(undefined);
                            setSearch(value);
                        }}
                    />
                }
            />
            {(query.isPending || (query.isError && !query.isFetchNextPageError)) && (
                <div className="p-4 sm:p-5">
                    <QueryStatus query={query} label="Reading requests…" source="Edge" />
                </div>
            )}
            {(partial || fewer) && (
                <div className="p-4 sm:p-5">
                    <Notice tone="warning">
                        {partial
                            ? "Some requests from this hour could not be read."
                            : `Chart counted ${expected}. The log shows ${entries.length} by start time.`}
                    </Notice>
                </div>
            )}
            {query.isSuccess && !partial && !fewer && entries.length === 0 && (
                <div className="p-4 sm:p-5">
                    <EmptyState
                        icon={Globe}
                        message={term ? "No matching requests." : empty}
                    />
                </div>
            )}
            <ScrollList
                key={term}
                label={title}
                triggerPrefix={prefix}
                rows={entries}
                framed
                className="rounded-none border-0 bg-transparent"
                getKey={(entry) => entry.id}
                continuation={listContinuation(query, "Reading more requests…")}
                renderItem={(entry) => (
                    <SecurityLine
                        triggerId={prefix + "-" + entry.id}
                        row={requestRow(entry)}
                        selected={entry.id === selection}
                        onOpen={() => select(entry.id)}
                    />
                )}
            />
            {selected && (
                <SecurityDetail
                    key={selected.id}
                    triggerId={prefix + "-" + selected.id}
                    row={requestRow(selected)}
                    checkedAt={selected.at}
                    controls={false}
                    unavailable={false}
                    onClose={() => select(undefined)}
                />
            )}
        </>
    );
}
