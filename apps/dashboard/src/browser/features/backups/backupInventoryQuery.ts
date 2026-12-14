import { queryRefresh } from "@homelab/ui";
import { queryOptions, useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";

const backupInventoryQuery = queryOptions({
    queryKey: ["operations", "backups"],
    queryFn: ({ signal }) => api.backups.inventory.query(undefined, { signal }),
    ...queryRefresh("normal"),
    retry: false,
});

/** Count each observed backup task once and keep stale values out of the health summary.
 * @returns Current counts, the highest priority task and the raw observations for inspection.
 */
export function useBackupInventory() {
    const query = useQuery(backupInventoryQuery);
    const data = query.data;
    const stale = !data?.configured || data.stale || query.isError;
    const rows = data?.inventory?.backups ?? [];
    const counts = { healthy: 0, running: 0, attention: 0, unknown: 0 };
    let issue: (typeof rows)[number] | undefined;
    let latest: string | undefined;
    for (const row of rows) {
        if (stale) {
            counts.unknown++;
            continue;
        }
        if (
            row.lastSuccessAt &&
            (!latest || Date.parse(row.lastSuccessAt) > Date.parse(latest))
        ) {
            latest = row.lastSuccessAt;
        }
        if (
            row.state === "failed" ||
            row.state === "overdue" ||
            row.state === "disabled"
        ) {
            counts.attention++;
            if (!issue || (row.state === "failed" && issue.state !== "failed"))
                issue = row;
        } else counts[row.state]++;
    }
    return { query, rows, stale, counts, issue, latest };
}
