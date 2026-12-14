import type { Session } from "@homelab/contracts/generated/http";
import type { QueryClient } from "@tanstack/react-query";
import * as v from "valibot";

function key(client: QueryClient) {
    const user = client.getQueryData<Session>(["identity", "session"])?.userId;
    return user ? `homelab:mira:last-chat:${user}` : undefined;
}

/**
 * Remember only the chat ID, separately for each account on this device.
 * @param client - Dashboard cache with the verified identity.
 * @param id - Active conversation displayed in the foreground, or null to keep the previous one.
 */
export function rememberChat(client: QueryClient, id: string | null) {
    if (!id) return;
    const name = key(client);
    try {
        if (name) localStorage.setItem(name, id);
    } catch {
        // Storage can be unavailable in private windows.
    }
}

/**
 * Read a hint for the server to check against the current owner's active chats.
 * @param client - Dashboard cache with the verified identity.
 * @returns A valid conversation ID, or null to use the usual history order.
 */
export function lastChat(client: QueryClient) {
    const name = key(client);
    try {
        const id = name && localStorage.getItem(name);
        if (v.is(v.pipe(v.string(), v.uuid()), id)) return id;
    } catch {
        // The history fallback needs no local state.
    }
    return null;
}
