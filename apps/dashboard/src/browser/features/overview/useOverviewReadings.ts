import { queryRefresh } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";

import { incidentSummary } from "../alerts/incidentQueries";
import { useBackupInventory } from "../backups/backupInventoryQuery";
import { configurationQuery } from "../configuration/configurationQuery";
import { useInfrastructure } from "../infrastructure/useInfrastructure";
import { workerOverviewQuery } from "../jobs/workerOverviewQuery";
import { restartPlansQuery } from "../maintenance/restartPlansQuery";
import { operatorInbox } from "../mira/operatorInbox";
import { useAgentRuns } from "../mira/useAgentRuns";
import { useRequestAttention } from "../mira/useRequestAttention";
import { useTaskColumn } from "../mira/useTaskColumn";
import { recentNotifications } from "../notifications/queries";
import { useSourceDependencies } from "../releases/useSourceDependencies";
import { summarizeUpdates, updateInventoryQuery } from "../updates/updateInventoryQuery";

const refresh = queryRefresh("normal");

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
    const inbox = useQuery(operatorInbox);
    const drafts = useRequestAttention(undefined, refresh.refetchInterval);
    const blocked = useTaskColumn("blocked", "", "all");
    const agents = useAgentRuns("active");
    const recent = useQuery(recentNotifications);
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
    const activity = [inbox, blocked, drafts.actions, agents.query, recent];
    // A retry without cached data temporarily changes an error back to pending.
    const failed = (q: (typeof queries)[number] | (typeof activity)[number]) =>
        q.isError || (q.isPending && q.errorUpdatedAt > 0);
    const unavailable = queries.every((q) => failed(q));
    // Never obscure independent requests or previously loaded activity during a partial outage.
    const disconnected = unavailable && activity.every((q) => failed(q));
    const retryQueries = disconnected ? [...queries, ...activity] : queries;
    const jobCount = (state: string) =>
        queue?.counts.find((row) => row.state === state)?.count ?? 0;
    return {
        inbox,
        drafts,
        blocked,
        agents,
        recent,
        disconnected,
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
        retrying: unavailable && retryQueries.some((q) => q.isFetching),
        retry: () => {
            for (const q of retryQueries) void q.refetch({ cancelRefetch: false });
        },
        jobCount,
    };
}
export type OverviewReadings = ReturnType<typeof useOverviewReadings>;
