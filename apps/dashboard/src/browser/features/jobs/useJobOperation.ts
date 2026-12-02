import { useContext } from "react";

import { useOperation } from "../operations/useOperation";
import { JobActivityContext } from "./JobActivityContext";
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
    return useOperation(async (input: T, signal) => {
        const result = await operation(input, signal);
        reveal?.();
        if (waitForCompletion) await waitForJob(result.id, signal);
        return result;
    });
}
