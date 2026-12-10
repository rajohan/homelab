import { useQuery, useQueryClient } from "@tanstack/react-query";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { describeConnection } from "./providerConnection";

/** Observe the shared ChatGPT sign-in and expose explicit actions for the current operator.
 * @returns The account's connection as every provider shows it, with the sign-in under
 * way, the owned verification code and the sign-in controls.
 */
export function useChatgptConnection() {
    const client = useQueryClient();
    const key = ["operations", "mira", "chatgpt"] as const;
    const status = useQuery({
        queryKey: key,
        queryFn: async ({ signal }) => {
            const next = await api.mira.chatgpt.status.query(undefined, { signal });
            const previous = client.getQueryData<typeof next>(key);
            if (
                next.account.state === "connected" &&
                (previous?.account.state !== "connected" ||
                    previous.login?.requestId !== next.login?.requestId)
            ) {
                void client.invalidateQueries({
                    queryKey: ["operations", "mira", "models"],
                });
                void client.invalidateQueries({
                    queryKey: ["operations", "mira", "status"],
                });
            }
            return next;
        },
        refetchInterval: 2000,
    });
    const start = useOperation((_: void, signal) =>
        api.mira.chatgpt.login.mutate(undefined, { signal })
    );
    const cancel = useOperation((id: string, signal) =>
        api.mira.chatgpt.cancel.mutate({ id }, { signal })
    );
    const data = status.isError ? undefined : status.data;
    const login = data?.login;
    const pending =
        !!login &&
        ["requested", "starting", "waiting"].includes(login.state) &&
        data?.online === true;
    const expiredCode = pending && Date.parse(login.expiresAt) <= status.dataUpdatedAt;
    const active = pending && !expiredCode;
    const state = data?.account.state;
    const needsSignIn = state === "expired" || state === "disconnected";
    const view = describeConnection(data?.account, data?.online, status.isError);
    let { label, description, tone } = view;
    if (active) {
        label = "Signing in";
        description = "Waiting for sign-in to finish.";
        tone = "info";
    } else if (expiredCode) {
        label = "Code expired";
        description = "Request a new code to continue.";
    } else if (needsSignIn && login?.state === "failed" && login.message) {
        description = login.message;
    }
    const canStart = !!(needsSignIn && data?.online && data.canManage && !pending);
    if (needsSignIn && data?.online && !data.canManage && !active)
        description = `An operator with worker-control permission can reconnect ${data.account.name}.`;
    const startLabel = state === "expired" ? "Sign in again" : "Sign in";
    const action = active ? "Continue sign-in" : startLabel;
    return {
        data,
        login,
        active,
        canStart,
        needsSignIn,
        label,
        description,
        tone,
        attention: active || view.attention,
        action,
        start,
        cancel,
        /** Request a new one-time code, when the operator may and none is on its way. */
        signIn: () => {
            if (!canStart || start.isPending) return;
            cancel.reset();
            start.mutate(undefined);
        },
    };
}

export type ChatgptConnectionState = ReturnType<typeof useChatgptConnection>;
