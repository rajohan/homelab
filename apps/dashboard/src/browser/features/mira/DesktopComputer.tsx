import {
    Button,
    ConfirmDialog,
    ErrorNotice,
    LoadingState,
    RefreshButton,
    SectionHeader,
    Switch,
} from "@homelab/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Download, Monitor, Plug, Square, Unplug } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import { WindowsUpdateProgress } from "../../desktopDialog/WindowsUpdateProgress";
import { hasDesktopBridge, requestDesktop } from "./desktopClient";
import { stateKey, useDesktopState } from "./useDesktopState";

/**
 * Render Windows-only connection controls using the shared Settings design.
 * @returns Local connection controls, or nothing in a normal browser.
 */
export function DesktopComputer() {
    const [forgetting, setForgetting] = useState(false);
    const queryClient = useQueryClient();
    const state = useDesktopState(true);
    const action = useMutation({
        mutationFn: (
            command:
                | "connect"
                | "stop"
                | "forget"
                | "update"
                | { action: "setPrereleases"; enabled: boolean }
                | { action: "chatComputer"; computer: string; enabled: boolean }
        ) => requestDesktop(typeof command === "string" ? { action: command } : command),
        onMutate: () => queryClient.cancelQueries({ queryKey: stateKey, exact: true }),
        onSuccess: (value) => queryClient.setQueryData(stateKey, value),
    });
    const startupKey = ["mira", "desktop", "startup"] as const;
    const startup = useQuery({
        queryKey: startupKey,
        queryFn: ({ signal }) => requestDesktop({ action: "startup" }, signal),
        enabled: hasDesktopBridge(),
        retry: false,
    });
    const setStartup = useMutation({
        mutationFn: (enabled: boolean) =>
            requestDesktop({ action: "setStartup", enabled }),
        onSuccess: (value) => queryClient.setQueryData(startupKey, value),
    });
    const startupControls = useRef<HTMLDivElement>(null);
    const restoreStartup = useRef(false);
    const checkingStartup = setStartup.isPending || startup.isFetching;
    useLayoutEffect(() => {
        if (checkingStartup || !restoreStartup.current) return;
        restoreStartup.current = false;
        // The retry button and switch replace each other. Respect focus moved elsewhere.
        if (document.activeElement === document.body) {
            startupControls.current?.querySelector("button")?.focus();
        }
    }, [checkingStartup, startup.error, setStartup.error]);
    if (!hasDesktopBridge()) return null;
    const current = state.data;
    const connectionError =
        state.error ?? (action.variables === "forget" ? null : action.error);
    const startupError = startup.error ?? setStartup.error;
    const connectionAction = current?.busy ? "stop" : "connect";
    const canChangeConnection = current?.busy ? current.canStop : current?.canStart;
    const pending = action.isPending ? action.variables : undefined;
    return (
        <section className="@container/desktop space-y-3 rounded-lg border border-primary-700 bg-surface-card p-4">
            <SectionHeader
                title="This Windows PC"
                icon={Monitor}
                description={
                    typeof current?.updatePercent === "number"
                        ? ""
                        : (current?.message ?? "")
                }
            />
            {typeof current?.updatePercent === "number" && (
                <WindowsUpdateProgress
                    label={current.message}
                    percent={current.updatePercent}
                />
            )}
            {state.isPending && <LoadingState label="Checking Windows app…" />}
            {connectionError && <ErrorNotice error={connectionError} />}
            {current && (
                <>
                    <div ref={startupControls} className="space-y-3 empty:hidden">
                        {startup.isPending && (
                            <LoadingState label="Checking Windows startup…" />
                        )}
                        {startupError && !state.error && (
                            <>
                                <ErrorNotice error={startupError} />
                                <RefreshButton
                                    pending={startup.isFetching}
                                    onClick={() => {
                                        restoreStartup.current = true;
                                        void startup
                                            .refetch()
                                            .then(() => setStartup.reset());
                                    }}
                                >
                                    Check startup again
                                </RefreshButton>
                            </>
                        )}
                        {!startupError && startup.data?.startOnLogin !== undefined && (
                            <Switch
                                label="Start with Windows"
                                description="Open Homelab in the tray and connect when you sign in."
                                checked={startup.data.startOnLogin}
                                disabled={checkingStartup}
                                onChange={(enabled) => {
                                    restoreStartup.current = true;
                                    setStartup.mutate(enabled);
                                }}
                            />
                        )}
                    </div>
                    {current.includePrereleases !== undefined && (
                        <Switch
                            label="Include pre-releases"
                            description="Check for alpha, beta, preview and release candidate builds on this PC."
                            checked={current.includePrereleases}
                            disabled={!current.canChangePrereleases || action.isPending}
                            onChange={(enabled) =>
                                action.mutate({ action: "setPrereleases", enabled })
                            }
                        />
                    )}
                    {current.computerId && current.chatControl !== undefined && (
                        <Switch
                            label="Computer use in chat"
                            description="Let Mira see all displays, click and type on this PC during direct chats."
                            checked={current.chatControl}
                            disabled={
                                action.isPending ||
                                (!current.chatControl && !current.canStop)
                            }
                            onChange={(enabled) => {
                                if (current.computerId)
                                    action.mutate({
                                        action: "chatComputer",
                                        computer: current.computerId,
                                        enabled,
                                    });
                            }}
                        />
                    )}
                    {!current.computerId && (
                        <p className="text-sm text-primary-400">
                            Use Pair computer to connect this PC. Chat and automations
                            work without PC pairing.
                        </p>
                    )}
                    <div className="grid gap-2 @min-[32rem]/desktop:grid-cols-3">
                        <Button
                            variant="secondary"
                            fullWidth
                            icon={current.busy ? Square : Plug}
                            busy={pending === connectionAction}
                            disabled={
                                pending
                                    ? pending !== connectionAction
                                    : !canChangeConnection
                            }
                            onClick={() => action.mutate(connectionAction)}
                        >
                            {current.busy ? "Stop" : "Connect"}
                        </Button>
                        <Button
                            variant="secondary"
                            fullWidth
                            icon={Download}
                            busy={pending === "update"}
                            disabled={pending ? pending !== "update" : !current.canUpdate}
                            onClick={() => action.mutate("update")}
                        >
                            Update app
                        </Button>
                        <Button
                            variant="secondary"
                            fullWidth
                            icon={Unplug}
                            disabled={
                                !current.canStart ||
                                !current.computerId ||
                                action.isPending
                            }
                            onClick={() => setForgetting(true)}
                        >
                            Remove pairing
                        </Button>
                    </div>
                    <p className="text-sm text-primary-400">
                        Screen access still requires your local approval.
                        {current.canStop &&
                            " Stop ends any connection and cancels pending app updates. Server work continues."}
                    </p>
                </>
            )}
            {forgetting && (
                <ConfirmDialog
                    title="Remove this PC's pairing?"
                    description="This removes the saved pairing from Windows. Revoke the computer in Settings to end server access too."
                    confirmLabel="Remove pairing"
                    confirmDisabled={!current?.canStart || !current.computerId}
                    onClose={() => setForgetting(false)}
                    onConfirm={async () => {
                        await action.mutateAsync("forget");
                        setForgetting(false);
                    }}
                />
            )}
        </section>
    );
}
