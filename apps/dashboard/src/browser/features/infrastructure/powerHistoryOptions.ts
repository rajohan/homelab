import type { HistoryRange } from "@homelab/contracts/infrastructure";
import { queryRefresh } from "@homelab/ui";
import { queryOptions } from "@tanstack/react-query";

import { api } from "../../api/client";

/** Share one UPS's bounded history and polling policy.
 * @param id - Inventory identifier of the UPS.
 * @param range - Requested historical window.
 * @returns Cacheable query options scoped to the exact UPS and window.
 */
export function powerHistoryOptions(id: string, range: HistoryRange) {
    return queryOptions({
        queryKey: ["operations", "infrastructure", "powerHistory", id, range],
        queryFn: ({ signal }) =>
            api.infrastructure.powerHistory.query({ id, range }, { signal }),
        staleTime: 60_000,
        ...queryRefresh("history"),
        retry: false,
    });
}
