import { useState } from "react";

import { JobEndedError } from "../jobs/waitForJob";

/** Give one change its request identity for as long as its outcome is unknown.
 * @returns The identity, and a runner that renews it once a job with it has ended refused.
 */
export function useRequest() {
    const [requestId, setRequestId] = useState(() => crypto.randomUUID());
    return {
        requestId,
        /** Run one attempt of the change with the current identity.
         * @param attempt - The submission, which waits until its job has ended.
         * @returns Completion once the change succeeded.
         */
        run: async (attempt: () => Promise<unknown>) => {
            try {
                await attempt();
            } catch (error) {
                // A job that ended is final, and the same identity would return it
                // again. An attempt that failed on the way keeps its identity, so the
                // next one finds the job that may already be running.
                if (error instanceof JobEndedError) setRequestId(crypto.randomUUID());
                throw error;
            }
        },
    };
}
