import { useContext, useEffect, useRef, useSyncExternalStore } from "react";

import { IdentityOwnerContext } from "../../identity/IdentityClientContext";
import attention from "./sounds/attention.wav";
import message from "./sounds/message.wav";
import notification from "./sounds/notification.wav";

const files = { message, notification, attention };
type Sound = keyof typeof files;
const key = "homelab.sounds";
const defaults = { enabled: false, message: true, notification: true, attention: true };
type Preferences = typeof defaults;

function read(): Preferences {
    try {
        const value = JSON.parse(
            localStorage.getItem(key) ?? "null"
        ) as Partial<Preferences> | null;
        if (
            value &&
            Object.keys(defaults).every(
                (k) => typeof value[k as keyof Preferences] === "boolean"
            )
        )
            return { ...defaults, ...value };
    } catch {
        // Audio is opt-in even if this browser blocks storage.
    }
    return defaults;
}

let current = read();
const listeners = new Set<() => void>();
function publish(next: Preferences) {
    current = next;
    for (const changed of listeners) changed();
}
function synchronize(event: StorageEvent) {
    if (event.key === key || event.key === null) publish(read());
}
function subscribe(onChange: () => void) {
    listeners.add(onChange);
    if (listeners.size === 1) globalThis.addEventListener("storage", synchronize);
    return () => {
        listeners.delete(onChange);
        if (listeners.size === 0) globalThis.removeEventListener("storage", synchronize);
    };
}

/** Observe the local audio switches in this window and other tabs.
 * @returns Browser preferences shared by Settings and live event listeners.
 */
export function useSounds() {
    return useSyncExternalStore(subscribe, () => current);
}

/** Change one audio switch while retaining the other choices.
 * @param field - Global playback or the individual event category.
 * @param enabled - The new value of the switch.
 * @returns False when the preference only survives in this tab.
 */
export function setSound(field: keyof Preferences, enabled: boolean) {
    const next = { ...current, [field]: enabled };
    publish(next);
    try {
        localStorage.setItem(key, JSON.stringify(next));
        return true;
    } catch {
        return false;
    }
}

/** Prepare one local notification effect for an event or an operator preview.
 * @param sound - The previously selected category, independent of playback preferences.
 * @returns An unstarted element owned by the caller, with no shared playback state.
 */
export function createSound(sound: Sound) {
    return new Audio(files[sound]);
}

async function playOnce(owner: string, sound: Sound, position: string) {
    const last = key + "." + sound + "." + owner;
    const play = async () => {
        if (!current.enabled || !current[sound]) return;
        try {
            const seen = localStorage.getItem(last);
            // A slower tab can deliver an older poll after another tab played.
            if (seen && /^\d+$/.test(seen) && BigInt(seen) >= BigInt(position)) return;
        } catch {
            if (!document.hasFocus()) return;
        }
        // A tab without playback permission must not claim another tab's sound.
        await createSound(sound).play();
        localStorage.setItem(last, position);
    };
    if (navigator.locks) await navigator.locks.request(last, play);
    else if (document.hasFocus()) await play();
}

/** Sound only a new event after observing the initial cursor. Old items, reads
 * and re-renders make no sound, including when the global switch is enabled.
 * @param sound - Notification type for this stream.
 * @param position - Latest committed sequence, or absent before the initial read.
 */
export function useSoundEvent(sound: Sound, position: string | null | undefined) {
    const owner = useContext(IdentityOwnerContext);
    // The identity boundary remounts the listeners when the session changes.
    const last = useRef<string | null>(null);
    useEffect(() => {
        last.current = observe(owner, sound, last.current, position);
    }, [owner, sound, position]);
}

function observe(
    owner: string | undefined,
    sound: Sound,
    before: string | null,
    position: string | null | undefined
) {
    if (!owner) return null;
    if (!position || !/^\d+$/.test(position)) return before;
    if (before !== null && BigInt(position) <= BigInt(before)) return before;
    if (before !== null && current.enabled && current[sound])
        void playOnce(owner, sound, position).catch(() => {
            // Browsers can require interaction. Do not replay missed alerts later.
        });
    return position;
}
