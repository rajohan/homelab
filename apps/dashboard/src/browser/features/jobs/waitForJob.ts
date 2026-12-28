import { api } from "../../api/client";

/** A job that ended without succeeding. Its outcome is final, unlike a failure to ask for it. */
export class JobEndedError extends Error {
    /** Keep the worker's own words for the operator.
     * @param message - Why the job did not succeed.
     */
    constructor(message: string) {
        super(message);
        this.name = "JobEndedError";
    }
}

/**
 * Wait for an accepted check without submitting a second job or installation.
 * @param id - Exact accepted job identity.
 * @param signal - Calling dialog lifetime.
 * @param failure - Override the worker message for an internal confirmation check.
 * @returns Completion only after the accepted job succeeds.
 */
export async function waitForJob(
    id: string,
    signal: AbortSignal,
    failure?: string
): Promise<void> {
    // The worker owns execution deadlines and retries. Queue time, large
    // inventories and paused workers must not invalidate a still-live check.
    while (true) {
        signal.throwIfAborted();
        const { run } = await api.jobs.detail.query({ id, limit: 1 }, { signal });
        if (run.state === "succeeded") return;
        if (run.state !== "queued" && run.state !== "running")
            throw new JobEndedError(
                failure ??
                    run.message ??
                    "The check did not finish. Open Jobs for details."
            );
        await new Promise<void>((resolve, reject) => {
            const abort = () => {
                clearTimeout(timer);
                signal.removeEventListener("abort", abort);
                reject(new Error("Preparation cancelled", { cause: signal.reason }));
            };
            const timer = setTimeout(() => {
                signal.removeEventListener("abort", abort);
                resolve();
            }, 1000);
            signal.addEventListener("abort", abort, { once: true });
            if (signal.aborted) abort();
        });
    }
}
