import type { TableSort } from "@homelab/contracts/tableSort";
import { queryRefresh, sortedListQuery } from "@homelab/ui";
import { infiniteQueryOptions, queryOptions } from "@tanstack/react-query";

import { api } from "../../api/client";
import { incidentPage } from "../../api/tablePages";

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
 * @param search - Free text matched before pagination across rule, host and service.
 * @param scope - Optional active or suppressed subset of the current feed.
 * @returns React Query options for the selected history.
 */
export function incidentOptions(
    state: "current" | "resolved",
    sort: TableSort,
    search: string,
    scope?: "active" | "suppressed"
) {
    const page = sortedListQuery(["operations", "alerts", state, search, scope], sort);
    return infiniteQueryOptions({
        ...page,
        queryFn: ({ pageParam, signal }) =>
            api.alerts.list.query(
                {
                    state,
                    ...(scope ? { scope } : {}),
                    ...(search ? { search } : {}),
                    activity: state === "current" && !pageParam,
                    ...incidentPage(pageParam, sort),
                },
                { signal }
            ),
        // Global counts do not depend on the search. Keep them in place
        // during a filter change without showing results from another list.
        placeholderData: (prior, previous) => {
            if (!prior || !prior.pages[0]) return;
            if (page.placeholderData(prior, previous)) return prior;
            return {
                pageParams: [undefined],
                pages: [{ ...prior.pages[0], incidents: [], nextCursor: null }],
            };
        },
        ...queryRefresh("fast"),
        retry: false,
    });
}

/** The rule list and incident inspector share a single freshness boundary and cached inventory. */
export const monitoringRules = queryOptions({
    queryKey: ["operations", "rules"],
    queryFn: ({ signal }) => api.alerts.rules.query(undefined, { signal }),
    ...queryRefresh("normal"),
    retry: false,
});
