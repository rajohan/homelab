import { queryRefresh } from "@homelab/ui";
import { queryOptions } from "@tanstack/react-query";

import { api } from "../../api/client";

export const updateInventoryQuery = queryOptions({
    queryKey: ["operations", "updates"],
    queryFn: ({ signal }) => api.updates.inventory.query(undefined, { signal }),
    ...queryRefresh("normal"),
    retry: false,
});

/** One configured source and its latest observation. */
export type UpdateSource = Awaited<
    ReturnType<typeof api.updates.inventory.query>
>[number];

/** Keep coverage and counts consistent between Overview and Updates.
 * @param sources - Last successful inventory, or undefined while unavailable.
 * @returns Current package counts and sources with incomplete coverage.
 */
export function summarizeUpdates(sources: readonly UpdateSource[] = []) {
    const reports = sources.flatMap((source) =>
        source.report && !source.stale ? [source.report] : []
    );
    const missingSources = sources.length - reports.length;
    const unknown = reports.reduce((total, r) => total + r.unknown, 0);
    const incompleteSources =
        missingSources + reports.filter((r) => r.unknown > 0).length;
    return {
        reports,
        missingSources,
        incompleteSources,
        unknown,
        available: reports.reduce((total, r) => total + r.available, 0),
        security: reports.reduce((total, r) => total + r.security, 0),
    };
}
