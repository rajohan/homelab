import { useQueryClient } from "@tanstack/react-query";
import { useContext } from "react";

import { useOperation } from "../operations/useOperation";
import { JobActivityContext } from "./JobActivityContext";
import { jobActivityQuery } from "./jobActivityQuery";
import { waitForJob } from "./waitForJob";

/**
 * Submit a manually requested job and reveal its activity only after server acceptance.
 * @param operation - Idempotent queue admission; an error never opens the activity panel.
 * @param waitForCompletion - Keep refresh controls pending until the accepted job finishes.
 * @returns The shared verified mutation with no automatic retry or modal navigation.
 */
export function useJobOperation<T>(
    operation: (input: T, signal: AbortSignal) => Promise<{ id: string }>,
    waitForCompletion = false
) {
    const reveal = useContext(JobActivityContext);
    const queries = useQueryClient();
    return useOperation(async (input: T, signal) => {
        const result = await operation(input, signal);
        // A first read started before admission cannot contain this job. React Query
        // otherwise reuses that in-flight request when the cache is still empty.
        const feed = { queryKey: jobActivityQuery.queryKey, exact: true };
        if (queries.getQueryState(feed.queryKey)?.status === "pending")
            void queries.cancelQueries(feed);
        // Other actions finish here and useOperation refreshes all operational data.
        // Checks keep their button busy through completion, so refresh the feed now.
        if (waitForCompletion) void queries.invalidateQueries(feed);
        reveal?.();
        if (waitForCompletion) await waitForJob(result.id, signal);
        return result;
    });
}
