import type { HistoryRange } from "@homelab/contracts/infrastructure";
import { ErrorNotice, LoadingState, queryRefresh } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";
import { ResourceHistoryCharts } from "./ResourceHistoryCharts";

/**
 * Load bounded resource history only while the application's details are open.
 * @returns Periodically refreshed charts for the selected time range.
 */
export function ApplicationHistory({
    id,
    range,
    name,
}: {
    readonly range: HistoryRange;
    readonly id: string;
    readonly name: string;
}) {
    const query = useQuery({
        queryKey: ["operations", "infrastructure", "applicationHistory", id, range],
        queryFn: ({ signal }) =>
            api.infrastructure.applicationHistory.query({ id, range }, { signal }),
        staleTime: 60_000,
        ...queryRefresh("history"),
        retry: false,
    });
    return (
        <>
            {query.isPending && <LoadingState label="Loading application history…" />}
            {query.isError && <ErrorNotice error={query.error} />}
            {query.data && (
                <ResourceHistoryCharts
                    name={name}
                    history={query.data}
                    diskLabel="Block I/O"
                />
            )}
        </>
    );
}
