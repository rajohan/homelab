import type { ToolContracts } from "@homelab/contracts/generated/tools";
import type { TableSort } from "@homelab/contracts/tableSort";
import { queryRefresh, sortedListQuery } from "@homelab/ui";
import { queryOptions, useInfiniteQuery } from "@tanstack/react-query";

import { api } from "../../api/client";
import { incidentPage } from "../../api/tablePages";
import { useExpired } from "../operations/useExpired";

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

type Alerts = ToolContracts["ops_alerts_list"];
const newest: TableSort = { id: "time", direction: "descending" };
export type IncidentHour = NonNullable<Alerts["unpagedOutput"]["activity"]>[number];
export type IncidentTransition = NonNullable<Alerts["input"]["hour"]>;

/** Page retained occurrences by their current state or the transition in a specific chart hour.
 * @param source - The feed, or an exact, unrounded hour anchor paired with the event kind.
 * @param sort - Server-side ordering, newest transition first by default.
 * @param search - Free text matched against rule, host and service.
 * @param scope - Optional current state filter.
 * @returns One feed with a shared freshness boundary for its status badges.
 */
export function useIncidentFeed(
    source: "current" | "resolved" | IncidentTransition,
    sort: TableSort = newest,
    search = "",
    scope?: "active" | "suppressed"
) {
    const hour = typeof source === "string" ? undefined : source;
    const page = sortedListQuery(
        [
            "operations",
            "alerts",
            typeof source === "string" ? source : source.kind,
            search,
            scope,
            hour?.start,
        ],
        sort
    );
    const query = useInfiniteQuery({
        ...page,
        queryFn: ({ pageParam, signal }) =>
            api.alerts.list.query(
                {
                    ...(typeof source === "string"
                        ? { state: source }
                        : { hour: source }),
                    ...(scope ? { scope } : {}),
                    ...(search ? { search } : {}),
                    activity: source === "current" && !pageParam,
                    ...incidentPage(pageParam, sort),
                },
                { signal }
            ),
        // Only the global summary can be carried across different feed filters.
        placeholderData: (prior, previous) => {
            if (!prior?.pages[0] || hour) return;
            if (page.placeholderData(prior, previous)) return prior;
            return {
                pageParams: [undefined],
                pages: [{ ...prior.pages[0], incidents: [], nextCursor: null }],
            };
        },
        ...queryRefresh("fast"),
        retry: false,
    });
    const data = query.data?.pages[0];
    const rows = query.data?.pages.flatMap((page) => page.incidents) ?? [];
    const expired = useExpired(
        Math.min(Date.parse(data?.capturedAt ?? ""), query.dataUpdatedAt || Infinity) +
            180_000
    );
    const unavailable =
        query.isError ||
        expired ||
        !data?.capturedAt ||
        query.data?.pages.some((page) => !page.configured || page.stale) === true;
    return { query, data, rows, unavailable, hour };
}

/** The rule list and incident inspector share a single freshness boundary and cached inventory. */
export const monitoringRules = queryOptions({
    queryKey: ["operations", "rules"],
    queryFn: ({ signal }) => api.alerts.rules.query(undefined, { signal }),
    ...queryRefresh("normal"),
    retry: false,
});
