import type { JobSummary } from "@homelab/contracts/operations";
import { type QueryClient, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef } from "react";

import { backupCatalogQuery } from "../backups/backupCatalogQuery";
import { configurationQuery } from "../configuration/configurationQuery";
import { dependencyQueryKey } from "../releases/useSourceDependencies";

type ObservedRuns = readonly Pick<JobSummary, "id" | "action" | "finishedAt">[];

function synchronizeUpdateCache(
    client: QueryClient,
    runs: ObservedRuns | undefined,
    seen: Set<string>
): Set<string> {
    if (!runs) return seen;
    const completed = runs.filter((run) => run.finishedAt !== null && !seen.has(run.id));
    if (completed.some((run) => run.action === "backups.control")) {
        void client.invalidateQueries({ queryKey: ["operations", "backups"] });
        void client.invalidateQueries({ queryKey: backupCatalogQuery.queryKey });
        void client.invalidateQueries({ queryKey: ["operations", "snapshots"] });
    }
    if (completed.some((run) => run.action === "homelab.dependencies"))
        void client.invalidateQueries({ queryKey: dependencyQueryKey });
    if (completed.some((run) => run.action.startsWith("updates.")))
        void client.invalidateQueries({ queryKey: ["operations", "updates"] });
    else if (completed.some((run) => run.action.startsWith("configuration.")))
        void client.invalidateQueries({ queryKey: configurationQuery.queryKey });
    return new Set(runs.filter((run) => run.finishedAt !== null).map((run) => run.id));
}

/**
 * Refresh observations when an update or backup job completes, independently of the open route.
 * @param runs - The operator's bounded activity response; each completion refreshes once.
 */
export function useJobCompletionRefresh(runs: ObservedRuns | undefined): void {
    const client = useQueryClient();
    const seen = useRef(new Set<string>());
    useEffect(() => {
        seen.current = synchronizeUpdateCache(client, runs, seen.current);
    }, [client, runs]);
}
