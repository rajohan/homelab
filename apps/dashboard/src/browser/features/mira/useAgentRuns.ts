import type { TableSort } from "@homelab/contracts/tableSort";
import { queryRefresh } from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";

import { api } from "../../api/client";
import { listContinuation, sortedListQuery } from "../../api/sortedListQuery";

/** Read one window of agent activity, independently of the history's current sort.
 * @param view - Active work only, or the full history.
 * @param sort - Optional server ordering within the view.
 * @returns The run rows and their shared paging controls.
 */
export function useAgentRuns(view: "active" | "history", sort: TableSort | null = null) {
    const query = useInfiniteQuery({
        ...sortedListQuery(["operations", "mira", "runs", view], sort),
        queryFn: ({ pageParam, signal }) =>
            api.mira.runs.list.query(
                {
                    activeOnly: view === "active",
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
