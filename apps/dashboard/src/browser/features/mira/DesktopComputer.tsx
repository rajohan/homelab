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
import { useState } from "react";

import { hasDesktopBridge, requestDesktop } from "./desktopClient";

/**
 * Render Windows-only connection controls using the shared Settings design.
 * @returns Local connection controls, or nothing in a normal browser.
 */
export function DesktopComputer() {
    const [forgetting, setForgetting] = useState(false);
    const queryClient = useQueryClient();
    const state = useQuery({
        queryKey: ["mira", "desktop"],
        queryFn: ({ signal }) => requestDesktop({ action: "state" }, signal),
        enabled: hasDesktopBridge(),
        refetchInterval: 2000,
        retry: false,
    });
    const action = useMutation({
        mutationFn: (action: "connect" | "stop" | "forget" | "update") =>
            requestDesktop({ action }),
        onSuccess: (value) => queryClient.setQueryData(["mira", "desktop"], value),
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
    if (!hasDesktopBridge()) return null;
    const current = state.data;
    const connectionError =
        state.error ?? (action.variables === "forget" ? null : action.error);
    const startupError = startup.error ?? setStartup.error;
    return (
        <section className="@container/desktop space-y-3 rounded-lg border border-primary-700 bg-surface-card p-4">
            <SectionHeader
                title="This Windows PC"
                icon={Monitor}
                description={current?.message ?? ""}
            />
            {state.isPending && <LoadingState label="Checking Windows app…" />}
            {connectionError && <ErrorNotice error={connectionError} />}
            {current && (
                <>
                    {startup.isPending && (
                        <LoadingState label="Checking Windows startup…" />
                    )}
                    {startupError && !state.error && (
                        <>
                            <ErrorNotice error={startupError} />
                            <RefreshButton
                                pending={startup.isFetching}
                                onClick={() => {
                                    void startup.refetch().then(() => setStartup.reset());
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
                            disabled={setStartup.isPending || startup.isFetching}
                            onChange={(enabled) => setStartup.mutate(enabled)}
                        />
                    )}
                    {!current.computerId && (
                        <p className="text-sm text-primary-400">
                            Use Pair computer to connect this PC. Chat and automations
                            work without PC pairing.
                        </p>
                    )}
                    <div className="grid gap-2 @min-[32rem]/desktop:grid-cols-3">
                        {current.busy ? (
                            <Button
                                variant="secondary"
                                fullWidth
                                busy={action.isPending && action.variables === "stop"}
                                disabled={!current.canStop || action.isPending}
                                onClick={() => action.mutate("stop")}
                            >
                                <Square size={16} aria-hidden="true" />
                                Stop connection
                            </Button>
                        ) : (
                            <Button
                                variant="secondary"
                                fullWidth
                                busy={action.isPending && action.variables === "connect"}
                                disabled={!current.canStart || action.isPending}
                                onClick={() => action.mutate("connect")}
                            >
                                <Plug size={16} aria-hidden="true" />
                                Connect
                            </Button>
                        )}
                        <Button
                            variant="secondary"
                            fullWidth
                            busy={action.isPending && action.variables === "update"}
                            disabled={!current.canUpdate || action.isPending}
                            onClick={() => action.mutate("update")}
                        >
                            <Download size={16} aria-hidden="true" />
                            Update app
                        </Button>
                        <Button
                            variant="secondary"
                            fullWidth
                            disabled={
                                !current.canStart ||
                                !current.computerId ||
                                action.isPending
                            }
                            onClick={() => setForgetting(true)}
                        >
                            <Unplug size={16} aria-hidden="true" />
                            Remove pairing
                        </Button>
                    </div>
                    <p className="text-sm text-primary-400">
                        Screen access still requires your local approval. Stopping the
                        connection leaves server work running.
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
