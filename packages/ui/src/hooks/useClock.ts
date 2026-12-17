import { useSyncExternalStore } from "react";

function clock(read: () => number, next: (value: number) => number) {
    const readers = new Set<() => void>();
    let timer: number;
    function schedule() {
        globalThis.clearTimeout(timer);
        timer = globalThis.setTimeout(refresh, Math.max(1, next(read()) - Date.now()));
    }
    function refresh() {
        schedule();
        for (const reader of readers) reader();
    }
    function subscribe(notify: () => void) {
        readers.add(notify);
        if (readers.size === 1) {
            document.addEventListener("visibilitychange", refresh);
            schedule();
        }
        return () => {
            readers.delete(notify);
            if (readers.size === 0) {
                globalThis.clearTimeout(timer);
                document.removeEventListener("visibilitychange", refresh);
            }
        };
    }
    return { subscribe, read };
}

const clocks = {
    second: clock(
        () => Math.floor(Date.now() / 1000) * 1000,
        (now) => now + 1000
    ),
    minute: clock(
        () => Math.floor(Date.now() / 60_000) * 60_000,
        (now) => now + 60_000
    ),
    // Calendar days can be 23 or 25 hours. Schedule against the next local midnight.
    day: clock(
        () => new Date().setHours(0, 0, 0, 0),
        (today) => new Date(today).setHours(24, 0, 0, 0)
    ),
};

/** Share one timer per display precision and refresh immediately on return.
 * @param precision - Smallest unit visible in the consuming control.
 * @returns The local start of the current second, minute or calendar day.
 */
export function useClock(precision: keyof typeof clocks) {
    const { subscribe, read } = clocks[precision];
    return new Date(useSyncExternalStore(subscribe, read, read));
}
