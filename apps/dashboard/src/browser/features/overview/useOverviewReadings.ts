import { useQuery } from "@tanstack/react-query";

import { incidentSummary } from "../alerts/incidentQueries";
import { useBackupInventory } from "../backups/backupInventoryQuery";
import { configurationQuery } from "../configuration/configurationQuery";
import { useInfrastructure } from "../infrastructure/useInfrastructure";
import { workerOverviewQuery } from "../jobs/workerOverviewQuery";
import { restartPlansQuery } from "../maintenance/restartPlansQuery";
import { useSourceDependencies } from "../releases/useSourceDependencies";
import { summarizeUpdates, updateInventoryQuery } from "../updates/updateInventoryQuery";

/** Read the same observations as the domain pages; only current samples contribute to live totals.
 * @returns Independent query states, current measurements and domain summaries.
 */
export function useOverviewReadings() {
    const infra = useInfrastructure();
    const incidents = useQuery(incidentSummary);
    const protection = useBackupInventory();
    const dependencies = useSourceDependencies();
    const updates = useQuery(updateInventoryQuery);
    const worker = useQuery(workerOverviewQuery);
    const restarts = useQuery(restartPlansQuery);
    const configuration = useQuery(configurationQuery);
    const page = incidents.data;
    const alerts =
        page?.configured && page.capturedAt && !page.stale && !incidents.isError
            ? page
            : undefined;
    const sources = updates.isError ? undefined : updates.data;
    const queue = worker.isError ? undefined : worker.data;
    const inventory = infra.stale ? undefined : infra.inventory;
    const hosts = inventory?.hosts ?? [],
        apps = inventory?.applications ?? [],
        probes = inventory?.services.filter((s) => s.kind === "probe") ?? [];

    const active = alerts?.counts.find((row) => row.state === "active")?.count ?? 0;
    const queries = [
        infra.query,
        incidents,
        protection.query,
        updates,
        dependencies.query,
        worker,
        restarts,
        configuration,
    ];
    // A retry without cached data temporarily changes an error back to pending.
    const unavailable = queries.every(
        (q) => q.isError || (q.isPending && q.errorUpdatedAt > 0)
    );
    const jobCount = (state: string) =>
        queue?.counts.find((row) => row.state === state)?.count ?? 0;
    return {
        infra,
        incidents,
        updates,
        dependencies,
        worker,
        restartPlans: restarts.isError ? undefined : restarts.data,
        hostConfiguration: configuration.isError ? undefined : configuration.data,
        alerts,
        protection,
        sources,
        ...summarizeUpdates(sources),
        queue,
        inventory,
        hosts,
        apps,
        probes,
        active,
        pending: queries.some((q) => q.isPending),
        unavailable,
        retrying: unavailable && queries.some((q) => q.isFetching),
        retry: () => {
            for (const q of queries) void q.refetch({ cancelRefetch: false });
        },
        jobCount,
    };
}
export type OverviewReadings = ReturnType<typeof useOverviewReadings>;
