import {
    checkDesktopVerificationInput,
    checkDesktopVerificationOutput,
} from "@homelab/contracts/generated/httpValidators";
import { Button, ErrorNotice, LoadingState, Modal } from "@homelab/ui";
import { VerificationMethods } from "@homelab/ui/identity";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { MessageSquare, ShieldCheck } from "lucide-react";
import { useEffect, useEffectEvent, useState } from "react";

import { api, dashboardErrorStatus } from "../../api/client";
import { useIdentityClient } from "../../identity/IdentityClientContext";
import { closeVerificationWindow } from "./desktopClient";

const actions = {
    open: "Open a tab",
    close: "Close the tab",
    select: "Switch tabs",
    back: "Go back",
    forward: "Go forward",
    navigate: "Open the address",
    reload: "Reload the page",
    clear: "Clear data for this site",
    devtools: "Open developer tools",
    viewport: "Resize the viewport",
    foreground: "Open on PC",
};

function verificationHost() {
    return (
        globalThis as typeof globalThis & {
            chrome?: {
                webview?: EventTarget & {
                    postMessage: (value: string | number[]) => void;
                };
            };
        }
    ).chrome?.webview;
}

function signedOut(error: unknown) {
    return dashboardErrorStatus(error) === 401;
}

/** Confirm the same pending browser action from either first-party surface.
 * @returns The account's standard verification methods for the currently active command.
 */
export function BrowserVerificationDialog({
    id,
    standalone = false,
    allowForeground,
}: {
    readonly id: string;
    readonly standalone?: boolean;
    readonly allowForeground?: () => Promise<void> | undefined;
}) {
    const identity = useIdentityClient();
    const [content, setContent] = useState<HTMLElement | null>(null);
    const queries = useQueryClient();
    const queryKey = ["mira", "browser-verification", id];
    const query = useQuery({
        queryKey,
        queryFn: ({ signal }) => {
            const wait = Boolean(queries.getQueryData(queryKey));
            return api.mira.browser.verification
                .query({ id, wait }, { signal })
                .catch((error: unknown) => {
                    if (!signedOut(error)) throw error;
                    void queries.invalidateQueries({ queryKey: ["identity", "session"] });
                    return null;
                });
        },
        enabled: (q) => q.state.data !== null,
        retry: false,
        gcTime: 120_000,
        refetchInterval: (q) => (q.state.data === null ? false : 350),
        refetchIntervalInBackground: true,
    });
    const closeLocally = async () => {
        await queries.cancelQueries({ queryKey, exact: true }, { revert: false });
        queries.setQueryData(queryKey, null);
    };
    const decision = useMutation({
        mutationFn: async (approve: boolean) => {
            if (approve && query.data?.action === "foreground") await allowForeground?.();
            return api.mira.browser.resolveVerification.mutate({ id, approve });
        },
        retry: false,
        gcTime: 0,
        onError: (error) => {
            if (signedOut(error)) {
                void closeLocally();
                void queries.invalidateQueries({ queryKey: ["identity", "session"] });
                return;
            }
            void queries.invalidateQueries({ queryKey });
        },
        onSuccess: async () => {
            await closeLocally();
            void queries.invalidateQueries({
                queryKey: ["operations", "mira", "browser-console"],
            });
            void queries.invalidateQueries({
                queryKey: ["operations", "mira", "browser-access"],
            });
        },
    });
    const finished = query.data === null;
    const { mutate } = decision;
    const dismiss = () => {
        // Closing a local dialog must still work if the session or connection expired.
        void closeLocally();
        if (!decision.isPending) mutate(false);
    };
    const dismissFromHost = useEffectEvent(dismiss);
    useEffect(() => {
        if (!standalone) return;
        const host = verificationHost();
        if (!host) return;
        if (finished) {
            closeVerificationWindow(id);
            return;
        }
        const panel = content?.closest<HTMLElement>('[data-ui="dialog-panel"]');
        if (!panel) return;
        const layout = () => {
            const { x, y, width, height } = panel.getBoundingClientRect();
            const scale = window.devicePixelRatio;
            const clip = [
                Math.floor(x * scale),
                Math.floor(y * scale),
                Math.ceil(width * scale),
                Math.ceil(height * scale),
            ];
            if (checkDesktopVerificationInput(clip)) host.postMessage(clip);
        };
        const observer = new ResizeObserver(layout);
        const cancel = (event: Event) => {
            if (
                "data" in event &&
                checkDesktopVerificationOutput(event.data) &&
                event.data === "cancel-browser-verification:" + id
            )
                dismissFromHost();
        };
        host.addEventListener("message", cancel);
        observer.observe(panel);
        window.addEventListener("resize", layout);
        panel.addEventListener("transitionend", layout);
        layout();
        return () => {
            observer.disconnect();
            host.removeEventListener("message", cancel);
            window.removeEventListener("resize", layout);
            panel.removeEventListener("transitionend", layout);
        };
    }, [standalone, id, finished, content]);
    if (query.data === null)
        return standalone && !verificationHost() ? (
            <main className="mx-auto flex min-h-dvh max-w-md flex-col items-center justify-center gap-4 px-4">
                <p>This browser verification has ended.</p>
                <Button icon={MessageSquare} onClick={() => location.assign("/mira")}>
                    Return to chat
                </Button>
            </main>
        ) : null;
    const action = query.data ? actions[query.data.action] : null;
    const finish = (approved: boolean) => {
        if (!decision.isPending) decision.mutate(approved);
    };
    const destination = query.data?.destination;
    return (
        <Modal
            contentRef={setContent}
            title="Confirm your identity"
            {...(action && {
                description:
                    action +
                    (destination ? " · " + destination : " on your paired PC") +
                    ". Confirm for this browser window.",
            })}
            onClose={dismiss}
        >
            {query.isPending && (
                <LoadingState label="Checking the browser session…" size="sm" />
            )}
            {query.error && <ErrorNotice error={query.error} />}
            {query.data?.fresh && (
                <Button
                    icon={ShieldCheck}
                    fullWidth
                    busy={decision.isPending}
                    onClick={() => finish(true)}
                >
                    {action}
                </Button>
            )}
            {query.data && !query.data.fresh && (
                <VerificationMethods client={identity} onVerified={() => finish(true)} />
            )}
            {decision.error && <ErrorNotice error={decision.error} />}
        </Modal>
    );
}
