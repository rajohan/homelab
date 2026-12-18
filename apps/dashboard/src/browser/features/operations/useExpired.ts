import { useSyncExternalStore } from "react";

/**
 * Expire a deadline even if the next data refresh stalls.
 * @param deadline - Absolute deadline in milliseconds. Missing dates count as expired.
 * @returns Whether the deadline has passed.
 */
export function useExpired(deadline: number) {
    return useSyncExternalStore(
        (notify) => {
            if (!Number.isFinite(deadline) || deadline <= Date.now()) return () => {};
            // A planned pause can be longer than the browser's signed 32-bit timer.
            let timer: ReturnType<typeof setTimeout>;
            function check() {
                const remaining = deadline - Date.now();
                if (remaining <= 0) notify();
                else timer = setTimeout(check, Math.min(remaining + 1, 2_147_483_647));
            }
            check();
            return () => clearTimeout(timer);
        },
        () => !Number.isFinite(deadline) || Date.now() >= deadline
    );
}
