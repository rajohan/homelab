import type { NotificationFilter } from "@homelab/contracts/notifications";
import { queryRefresh } from "@homelab/ui";
import { queryOptions } from "@tanstack/react-query";

import { api } from "../../api/client";

export const notificationQueryKey = ["notifications"] as const;

/** Poll only the five visible items on Overview, even after opening a long history. */
export const recentNotifications = queryOptions({
    queryKey: [...notificationQueryKey, "recent"],
    queryFn: ({ signal }) => api.notifications.list.query({ limit: 5 }, { signal }),
    ...queryRefresh("fast"),
    retry: false,
});

/**
 * Keep each filtered inbox history in its own cursor sequence.
 * @param filters - Current server-side acknowledgement and severity filters.
 * @returns Stable infinite-query options with no automatic mutation replay.
 */
export function notificationHistoryOptions(filters: NotificationFilter) {
    return {
        queryKey: [...notificationQueryKey, "history", filters],
        initialPageParam: undefined as string | undefined,
        queryFn: ({
            pageParam,
            signal,
        }: {
            pageParam: string | undefined;
            signal: AbortSignal;
        }) =>
            api.notifications.list.query(
                { ...filters, ...(pageParam ? { before: pageParam } : {}) },
                { signal }
            ),
        getNextPageParam: (
            page: Awaited<ReturnType<typeof api.notifications.list.query>>
        ) => page.nextCursor ?? undefined,
        ...queryRefresh("fast"),
        retry: false,
    };
}
