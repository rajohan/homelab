import type { Session } from "@homelab/contracts/generated/http";
import type { QueryClient } from "@tanstack/react-query";

const queryKey = ["identity", "session"];

/** Keep the shell's passive sign-in check running while a call can transmit media.
 * @param queries - Dashboard cache with the original authenticated session.
 * @param signal - Release the observer when capture ends.
 * @param stop - Immediately close the peer and devices without saving more messages.
 */
export function watchCallSession(
    queries: QueryClient,
    signal: AbortSignal,
    stop: () => void
) {
    const original = queries.getQueryData<Session>(queryKey);
    if (!original?.authenticated || !original.userId || !original.sessionId) {
        stop();
        return;
    }
    const { userId, sessionId } = original;
    const started = Date.now();
    function check() {
        const current = queries.getQueryState<Session>(queryKey);
        if (
            !current?.data?.authenticated ||
            current.data.setupRequired ||
            current.data.userId !== userId ||
            current.data.sessionId !== sessionId ||
            current.status === "error" ||
            Date.now() - Math.max(started, current.dataUpdatedAt) >= 30_000
        ) {
            stop();
            return;
        }
        return current.dataUpdatedAt;
    }
    function poll() {
        const last = check();
        // Reuse foreground polls. Hidden tabs and calls without a transcript
        // still need authorization even when no other API request is pending.
        if (last !== undefined && Date.now() - last >= 15_000)
            void queries.refetchQueries(
                { queryKey, exact: true },
                { cancelRefetch: false }
            );
    }
    const cache = queries.getQueryCache();
    const session = cache.find({ queryKey, exact: true });
    const unsubscribe = cache.subscribe(({ query }) => {
        if (query === session) check();
    });
    const timer = setInterval(poll, 5000);
    document.addEventListener("visibilitychange", poll, { signal });
    document.addEventListener("freeze", stop, { signal });
    signal.addEventListener(
        "abort",
        () => {
            clearInterval(timer);
            unsubscribe();
        },
        { once: true }
    );
    poll();
}
