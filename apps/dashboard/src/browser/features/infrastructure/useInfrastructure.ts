import { queryRefresh } from "@homelab/ui";
import { queryOptions, useQuery } from "@tanstack/react-query";
import { useSyncExternalStore } from "react";

import { api } from "../../api/client";

const inventoryQuery = queryOptions({
    queryKey: ["operations", "infrastructure", "inventory"],
    queryFn: ({ signal }) => api.infrastructure.inventory.query(undefined, { signal }),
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
 * @returns One cached observation with its request outcome and sample freshness.
 */
export function useInfrastructure() {
    const query = useQuery(inventoryQuery);
    const inventory = query.data?.inventory;
    const configured = query.data?.configured ?? true;
    // Expire by capture time even if polling stops. An ordinary cache
    // invalidation while a refresh is in flight does not age the measurement.
    const captured = Date.parse(inventory?.capturedAt ?? "");
    const expires = Math.min(captured, query.dataUpdatedAt) + 180_000;
    const expired = useSyncExternalStore(
        (notify) => {
            const remaining = expires - Date.now();
            if (!(remaining > 0)) return () => {};
            const timer = setTimeout(notify, remaining + 1);
            return () => clearTimeout(timer);
        },
        () => !Number.isFinite(expires) || Date.now() >= expires
    );
    const stale = query.isError || !configured || !inventory || expired;
    return { query, inventory, stale, configured };
}
