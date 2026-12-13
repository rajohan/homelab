import { queryRefresh } from "@homelab/ui";
import { queryOptions, useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";

const inventoryQuery = queryOptions({
    queryKey: ["operations", "infrastructure", "inventory"],
    queryFn: async ({ signal }) => ({
        ...(await api.infrastructure.inventory.query(undefined, { signal })),
        checkedAt: Date.now(),
    }),
    ...queryRefresh("fast"),
    retry: false,
});

/** Read the parent inventory's metrics capability without another poll.
 * @returns False only when the server explicitly reports no metrics endpoint.
 */
export function useMetricsConfigured() {
    return (
        useQuery({ ...inventoryQuery, enabled: false, select: (data) => data.configured })
            .data !== false
    );
}

/**
 * Share inventory polling and freshness across Overview and Infrastructure.
 * @returns One cached observation with its request outcome and checked time.
 */
export function useInfrastructure() {
    const query = useQuery(inventoryQuery);
    const inventory = query.data?.inventory;
    const configured = query.data?.configured ?? true;
    const stale =
        query.isError ||
        !configured ||
        !inventory ||
        Date.parse(inventory.capturedAt) < (query.data?.checkedAt ?? 0) - 180_000;
    return { query, inventory, stale, configured };
}
