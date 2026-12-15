import { useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";

/** Follow one action using the same permissions and cache in receipts and reviews.
 * @param action - Kind and identifier of the requested action.
 * @returns The current record, loading state and retry controls.
 */
export function useActionDetails({
    kind,
    id,
}: Parameters<typeof api.mira.proposals.action.query>[0]) {
    const scope = kind === "job" ? "code_jobs" : kind;
    return useQuery({
        queryKey: ["operations", "mira", scope, "review", id],
        queryFn: ({ signal }) =>
            api.mira.proposals.action.query({ kind, id }, { signal }),
        refetchInterval: kind === "job" ? 3000 : 5000,
        gcTime: 0,
    });
}
