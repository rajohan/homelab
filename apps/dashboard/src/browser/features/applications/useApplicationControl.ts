import { queryRefresh } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";
import { useExpired } from "../operations/useExpired";

/** Read container control availability independently of the monitoring collector.
 * @returns The original inventory and host-specific action and log capabilities.
 */
export function useApplicationControl() {
    const query = useQuery({
        queryKey: ["operations", "applications", "inventory"],
        queryFn: ({ signal }) => api.applications.inventory.query(undefined, { signal }),
        ...queryRefresh("fast"),
        retry: false,
    });
    const hosts = query.data?.inventory?.hosts ?? [];
    // Use the same two-minute limit as the worker snapshot check, even if a refresh stalls.
    const captured = Date.parse(query.data?.inventory?.capturedAt ?? "");
    const expired = useExpired(Math.min(captured, query.dataUpdatedAt) + 120_000);
    const ready = Boolean(
        query.data?.configured && query.data.fresh && !query.isError && !expired
    );
    return {
        query,
        ready,
        hosts,
        containers: hosts.flatMap((host) => host.applications),
        projects: query.data?.projects ?? [],
        available: (host: string) =>
            ready && hosts.some((item) => item.id === host && item.available),
        logsAvailable: (host: string) => query.data?.logHosts.includes(host) ?? false,
    };
}
