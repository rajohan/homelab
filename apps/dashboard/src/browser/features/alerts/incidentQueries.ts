import type { TableSort } from "@homelab/contracts/tableSort";
import { queryRefresh } from "@homelab/ui";
import { infiniteQueryOptions, queryOptions } from "@tanstack/react-query";

import { api } from "../../api/client";
import { incidentPage, sortedListQuery } from "../../api/sortedListQuery";

/** Keep the summary and detail freshness check independent of previously loaded history pages. */
export const incidentSummary = queryOptions({
    queryKey: ["operations", "alerts", "current", "summary"],
    queryFn: ({ signal }) =>
        api.alerts.list.query(
            {
                state: "current",
                limit: 1,
                sort: { id: "priority", direction: "descending" },
            },
            { signal }
        ),
    ...queryRefresh("fast"),
    retry: false,
});

/** Page through the current or resolved incident feed.
 * @param state - Current problems or resolved history.
 * @param sort - Server-side ordering shown by the feed.
 * @returns React Query options for the selected history.
 */
export function incidentOptions(state: "current" | "resolved", sort: TableSort) {
    return infiniteQueryOptions({
        ...sortedListQuery(["operations", "alerts", state], sort),
        queryFn: ({ pageParam, signal }) =>
            api.alerts.list.query(
                { state, ...incidentPage(pageParam, sort) },
                { signal }
            ),
        ...queryRefresh("fast"),
        retry: false,
    });
}
