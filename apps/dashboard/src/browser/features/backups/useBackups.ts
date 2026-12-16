import { queryRefresh } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";

import { inventoryQuery } from "../infrastructure/useInfrastructure";
import { useExpired } from "../operations/useExpired";
import { backupCatalogQuery } from "./backupCatalogQuery";
import { useBackupInventory } from "./backupInventoryQuery";
import { backupTargets } from "./backupTargets";

/** Read the same targets on the Backups page and in a linked inspector.
 * @returns Independent job and PBS availability, retained observations, counts and current names.
 */
export function useBackups() {
    const jobs = useBackupInventory();
    const query = useQuery(backupCatalogQuery);
    const data = query.data;
    const groups = data?.inventory?.groups ?? [];
    const captured = Date.parse(data?.inventory?.capturedAt ?? "");
    const expired = useExpired(Math.min(captured, query.dataUpdatedAt) + 900_000);
    const stale = !data?.configured || data.stale || query.isError || expired;
    const inventory = useQuery({
        ...inventoryQuery,
        ...queryRefresh("history"),
        enabled: groups.some((g) => g.summary?.taskId && /^(vm|ct)\//.test(g.name)),
    });
    const guests = inventory.data?.inventory;
    const namesExpired = useExpired(
        Math.min(Date.parse(guests?.capturedAt ?? ""), inventory.dataUpdatedAt) + 180_000
    );
    const hosts =
        namesExpired || !inventory.data?.configured || inventory.isError
            ? []
            : (guests?.hosts ?? []);
    const catalog = { groups, query, stale };
    return { jobs, catalog, ...backupTargets(jobs, catalog, hosts) };
}

export type BackupsSource = ReturnType<typeof useBackups>;
