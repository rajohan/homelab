import type { ToolContracts } from "@homelab/contracts/generated/tools";

import { api } from "../../api/client";
import { waitForJob } from "../jobs/waitForJob";

type PreparationInput = ToolContracts["ops_updates_prepare"]["input"];

/**
 * Await the shared read-only worker check before showing an exact update confirmation.
 * @param input - Stable request identity and optional configured host or target scope.
 * @param signal - Dialog lifetime; cancellation never submits an installation.
 * @returns Completion only after a successful current inventory check.
 */
export async function prepareUpdate(
    input: PreparationInput,
    signal: AbortSignal
): Promise<void> {
    signal.throwIfAborted();
    const { id } = await api.updates.prepare.mutate(input, { signal });
    await waitForJob(
        id,
        signal,
        "Current software status could not be refreshed. Open Jobs to inspect the check before updating."
    );
}
