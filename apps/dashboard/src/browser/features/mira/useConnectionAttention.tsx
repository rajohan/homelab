import { ErrorNotice } from "@homelab/ui";
import { CircleX, CloudOff, KeyRound, LoaderCircle, LogIn } from "lucide-react";

import { ATTENTION_PRIORITY, type AttentionItem } from "./attention";
import { AttentionIcon } from "./AttentionIcon";
import { ChatgptSignInCode } from "./ChatgptSignInCode";
import type { ChatgptConnectionState } from "./useChatgptConnection";
import { useProviderConnections } from "./useProviderConnections";

const text = "ps-7 text-sm text-primary-300";

/**
 * What Mira's connections need from the operator: Mira offline, or a provider account to
 * sign in again. The account signed in here signs in right in the card, with its one-time
 * code; another one says who can renew it.
 * @param auth - The operator's ChatGPT sign-in.
 * @returns The items for the attention slot, one while Mira is offline.
 */
export function useConnectionAttention(auth: ChatgptConnectionState): AttentionItem[] {
    const { runtime, connections } = useProviderConnections(auth);
    const offline = runtime?.online === false;
    // While Mira is offline every account says so, and one item is enough.
    const waiting = connections
        .filter(({ view }) => view.attention)
        .slice(0, offline ? 1 : undefined);
    return waiting.map(({ account, view }): AttentionItem => {
        if (offline)
            return {
                id: "connection:offline",
                priority: ATTENTION_PRIORITY.offline,
                title: "Mira is offline",
                line: view.description,
                picture: <AttentionIcon icon={CloudOff} tone="danger" />,
                body: <p className={text}>{view.description}</p>,
                actions: [],
            };
        const own = account.provider === auth.data?.account.provider;
        // A transient provider check needs no action and another provider may
        // still be serving the conversation. Keep answerable cards in front.
        const passive = own
            ? auth.data?.online &&
              auth.data.account.state === "error" &&
              !auth.active &&
              !auth.start.isPending
            : account.state === "error";
        const base = {
            id: `connection:${account.provider}`,
            priority: passive
                ? ATTENTION_PRIORITY.reconnecting
                : ATTENTION_PRIORITY.signIn,
            title: `${account.name} · ${view.label}`,
            line: view.description,
            picture: <AttentionIcon icon={KeyRound} tone="warning" />,
        };
        if (!own)
            return {
                ...base,
                body: <p className={text}>{view.description}</p>,
                actions: [],
            };
        const { login, start, cancel } = auth;
        const code =
            auth.active && login?.userCode && login.verificationUrl ? login : undefined;
        const preparing = !code && (auth.active || start.isPending);
        let message = auth.description;
        if (preparing && !auth.leaving)
            message = "Requesting a one-time code from OpenAI…";
        else if (login?.state === "cancelled")
            message = "Sign-in cancelled. You can request another code.";
        const actions: AttentionItem["actions"][number][] = [];
        if (auth.active && !auth.leaving && login && auth.data?.canManage)
            actions.push({
                label: "Cancel sign-in",
                icon: CircleX,
                variant: "secondary",
                busy: cancel.isPending,
                busyLabel: "Cancelling sign-in…",
                onClick: () => cancel.mutate(login.requestId),
            });
        if (!auth.active && auth.canStart)
            actions.push({
                label: auth.action,
                icon: LogIn,
                busy: start.isPending,
                busyLabel: "Requesting a code…",
                onClick: auth.signIn,
            });
        return {
            ...base,
            title: `${account.name} · ${auth.label}`,
            line: message,
            expand: auth.active || start.isPending,
            body: (
                <>
                    {code?.userCode && code.verificationUrl ? (
                        <ChatgptSignInCode
                            code={code.userCode}
                            url={code.verificationUrl}
                        />
                    ) : (
                        <output className={`flex items-start gap-2 ${text}`}>
                            {preparing && (
                                <LoaderCircle
                                    size={16}
                                    aria-hidden="true"
                                    className="mt-0.5 shrink-0 text-accent-300 motion-safe:animate-spin"
                                />
                            )}
                            {message}
                        </output>
                    )}
                    {(start.error || cancel.error) && (
                        <ErrorNotice error={start.error ?? cancel.error} />
                    )}
                </>
            ),
            actions,
        };
    });
}
