import { availableSourceUpdates } from "@homelab/contracts/sourceDependencies";
import { queryRefresh } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";

export const dependencyQueryKey = ["operations", "releases", "dependencies"] as const;

/** Share one observation between Overview and Updates. A missing check is never a zero.
 * @returns Current proposals, check coverage and the release's dependency rows.
 */
export function useSourceDependencies() {
    const query = useQuery({
        queryKey: dependencyQueryKey,
        queryFn: ({ signal }) => api.releases.dependencies.query(undefined, { signal }),
        ...queryRefresh("normal"),
        retry: false,
    });
    const snapshot = query.data?.snapshot;
    const items = snapshot?.value.items ?? query.data?.pending ?? [];
    const fresh = Boolean(
        query.data?.configured && snapshot?.fresh && !query.isError && items.length > 0
    );
    const available =
        fresh && snapshot ? availableSourceUpdates(snapshot.value.items) : [];
    const unknown = fresh ? items.filter((item) => item.status === "unknown").length : 0;
    function summary() {
        if (query.isPending) return "Checking…";
        if (query.isError) return "Unavailable";
        if (!query.data?.configured) return "Not configured";
        if (!snapshot) return "Awaiting check";
        if (!fresh) return "Outdated check";
        if (available.length === 1) return "1 update available";
        if (available.length > 0) return `${available.length} updates available`;
        return unknown ? "Incomplete check" : "Up to date";
    }
    return { query, snapshot, items, fresh, available, unknown, summary: summary() };
}
