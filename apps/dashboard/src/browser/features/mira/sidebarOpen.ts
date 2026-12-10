import { useSyncExternalStore } from "react";
import * as v from "valibot";

const key = "homelab:mira:sidebar:v1";
const schema = v.record(v.string(), v.boolean());
const listeners = new Set<() => void>();
let stored: Readonly<Record<string, boolean>> | undefined;

function read(): Readonly<Record<string, boolean>> {
    if (stored) return stored;
    try {
        const parsed = v.safeParse(
            schema,
            JSON.parse(globalThis.localStorage.getItem(key) ?? "{}")
        );
        stored = parsed.success ? parsed.output : {};
    } catch {
        stored = {};
    }
    return stored;
}

function subscribe(listener: () => void) {
    listeners.add(listener);
    return () => listeners.delete(listener);
}

/**
 * Whether a part of the chat sidebar is open now, outside rendering.
 * @param id - The part's key, as {@link useSidebarOpen} takes it.
 * @param initial - Whether it is open before the operator first opens or closes it.
 * @returns Whether it is open.
 */
export function isSidebarOpen(id: string, initial: boolean): boolean {
    return read()[id] ?? initial;
}

/**
 * Whether a part of the chat sidebar is open, remembered in this browser so it stays as
 * the operator left it, and shared by the rail and the history dialog.
 * @param id - The section, channel, agent or Mira, such as `agent:<id>`.
 * @param initial - Whether it is open before the operator first opens or closes it.
 * @returns Whether it is open, and a setter that remembers the choice.
 */
export function useSidebarOpen(
    id: string,
    initial: boolean
): readonly [boolean, (open: boolean) => void] {
    const open = useSyncExternalStore(subscribe, () => read()[id] ?? initial);
    const setOpen = (next: boolean) => {
        stored = { ...read(), [id]: next };
        try {
            globalThis.localStorage.setItem(key, JSON.stringify(stored));
        } catch {
            /* The sidebar still opens and closes when browser storage is unavailable. */
        }
        for (const listener of listeners) listener();
    };
    return [open, setOpen] as const;
}
