import { useSyncExternalStore } from "react";

/**
 * Expire a short-lived observation even if its next refresh stalls.
 * @param deadline - Absolute deadline in milliseconds. Missing dates count as expired.
 * @returns Whether the deadline has passed.
 */
export function useExpired(deadline: number) {
    return useSyncExternalStore(
        (notify) => {
            const remaining = deadline - Date.now();
            if (!(remaining > 0)) return () => {};
            const timer = setTimeout(notify, remaining + 1);
            return () => clearTimeout(timer);
        },
        () => !Number.isFinite(deadline) || Date.now() >= deadline
    );
}
