import type { TableSort } from "@homelab/contracts/tableSort";
import { listContinuation, queryRefresh, sortedListQuery } from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";

import { api } from "../../api/client";

/** Read one window of agent activity, independently of the history's current sort.
 * @param view - Active work or the full history.
 * @param sort - Optional server ordering within the view.
 * @param filter - Server-side selection applied before sorting and paging.
 * @returns The run rows and their shared paging controls.
 */
export function useAgentRuns(
    view: "active" | "history",
    sort: TableSort | null = null,
    filter?: {
        readonly search: string;
        readonly automationId?: string;
        readonly automationsOnly?: boolean;
    }
) {
    const query = useInfiniteQuery({
        ...sortedListQuery(
            [
                "operations",
                "mira",
                "runs",
                view,
                filter?.search,
                filter?.automationId,
                filter?.automationsOnly,
            ],
            sort
        ),
        queryFn: ({ pageParam, signal }) =>
            api.mira.runs.list.query(
                {
                    activeOnly: view === "active",
                    ...filter,
                    ...(sort ? { sort } : {}),
                    ...(pageParam ? { cursor: pageParam } : {}),
                },
                { signal }
            ),
        ...queryRefresh("fast"),
    });
    const rows = query.data?.pages.flatMap((page) => page.rows) ?? [];
    return {
        query,
        rows,
        continuation: listContinuation(query, "Loading more agent runs…"),
    };
}
