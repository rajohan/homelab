import { httpOperations } from "@homelab/contracts/generated/http";
import { type QueryClient, useQueryClient } from "@tanstack/react-query";
import { useState, useSyncExternalStore } from "react";

const retries = [1000, 2000, 5000, 15_000];

/** One conversation's change notices over a connection that reconnects itself. Each
 * notice reads the conversation again. A notice that arrives during a read asks for one
 * more read when that one ends, so the last change is never missed.
 * @param client - The query client that holds the conversation.
 * @param id - The conversation to follow.
 * @returns A store whose value says whether the connection is open.
 */
function watchChat(client: QueryClient, id: string) {
    const queryKey = ["operations", "mira", "conversation", id];
    let open = false;
    let busy = false;
    let again = false;
    async function read() {
        if (busy) {
            again = true;
            return;
        }
        busy = true;
        try {
            do {
                again = false;
                await client.refetchQueries(
                    { queryKey, exact: true },
                    { cancelRefetch: false }
                );
            } while (again);
        } finally {
            busy = false;
        }
    }
    return {
        snapshot: () => open,
        subscribe: (listener: () => void) => {
            let socket: WebSocket | undefined;
            let timer: ReturnType<typeof setTimeout> | undefined;
            let attempt = 0;
            let stopped = false;
            function connect() {
                const url = new URL(httpOperations.miraChatChanges.path, location.href);
                url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
                url.searchParams.set("id", id);
                const current = new WebSocket(
                    url,
                    httpOperations.miraChatChanges.subprotocol
                );
                socket = current;
                current.addEventListener("open", () => {
                    if (stopped) return;
                    attempt = 0;
                    open = true;
                    listener();
                    // Anything that changed while no connection was open is read now.
                    void read();
                });
                current.addEventListener("message", () => {
                    if (!stopped) void read();
                });
                current.addEventListener("close", () => {
                    if (stopped) return;
                    open = false;
                    listener();
                    timer = setTimeout(
                        connect,
                        retries[Math.min(attempt, retries.length - 1)]
                    );
                    attempt += 1;
                });
            }
            connect();
            return () => {
                stopped = true;
                open = false;
                clearTimeout(timer);
                socket?.close();
            };
        },
    };
}

/** Read a conversation as soon as the server reports that it changed.
 * @param id - The conversation to follow.
 * @returns Whether the connection is open, so the caller can slow its own timer.
 */
export function useChatChanges(id: string): boolean {
    const client = useQueryClient();
    // ChatPanel is keyed by conversation. Release its watcher with the panel.
    const [watch] = useState(() => watchChat(client, id));
    return useSyncExternalStore(watch.subscribe, watch.snapshot);
}
