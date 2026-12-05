import { taskReferenceBatchSize } from "@homelab/contracts/mira";
import { useQuery } from "@tanstack/react-query";
import { createContext } from "react";

import { api } from "../../api/client";
import { nonEmpty } from "../../api/nonEmpty";

export const ValidTaskNumbers = createContext<ReadonlySet<number>>(new Set());

/** Validate a document's distinct task numbers in bounded, cancellable batches.
 * @param key - Sorted, comma-separated task numbers from editable or rendered prose.
 * @returns The accessible task numbers in the current document.
 */
export function useTaskReferences(key: string): ReadonlySet<number> {
    const tasks = useQuery({
        queryKey: ["operations", "mira", "task-references", key],
        enabled: Boolean(key),
        staleTime: 15_000,
        queryFn: async ({ signal }) => {
            const ids = key.split(",").map(Number);
            const result: number[] = [];
            for (let i = 0; i < ids.length; i += taskReferenceBatchSize) {
                const batch = ids.slice(i, i + taskReferenceBatchSize);
                result.push(
                    ...(await api.mira.tasks.references.query(
                        { numbers: nonEmpty(batch) },
                        { signal }
                    ))
                );
            }
            return result;
        },
    });
    return new Set(tasks.isError ? [] : tasks.data);
}
