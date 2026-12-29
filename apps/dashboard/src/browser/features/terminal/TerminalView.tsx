import { Button, EmptyState } from "@homelab/ui";
import { Lock, LockOpen, RefreshCw } from "lucide-react";
import {
    type Ref,
    useEffect,
    useEffectEvent,
    useImperativeHandle,
    useRef,
    useState,
} from "react";

import { useIdentityClient } from "../../identity/IdentityClientContext";
import {
    closeTerminal,
    type TerminalClosed,
    type TerminalReady,
} from "./terminalConnection";
import { TerminalController, type TerminalStatus } from "./terminalController";
import { TerminalTools } from "./TerminalTools";

export interface TerminalHandle {
    /** Give the shell input after the operator selected it. */
    readonly activate: () => void;
    readonly focus: () => void;
    /** End the shell for good, after a connection attempt on its way has settled. */
    readonly close: () => Promise<TerminalClosed>;
    /** The view's identifier, once it has mounted. */
    readonly view: () => string | undefined;
}

/** Say the idle time the terminal host reported, in minutes when it is whole minutes.
 * @param seconds - The idle time in seconds, if the catalog has arrived.
 * @returns The time as words for the lock screen.
 */
function idleTime(seconds: number | undefined) {
    if (seconds === undefined) return "a while";
    if (seconds % 60 !== 0) return `${seconds} seconds`;
    const minutes = seconds / 60;
    return minutes === 1 ? "1 minute" : `${minutes} minutes`;
}

/** Show one shell in xterm.js and keep it attached across brief disconnects.
 * @returns The terminal with its connection status and recovery action.
 */
export function TerminalView({
    target,
    session,
    take,
    label,
    idleSeconds,
    onReady,
    onSwitched,
    ref,
}: {
    readonly target: string;
    /** A running shell to resume instead of opening a new one. */
    readonly session: string | undefined;
    /** Whether the operator opened or selected this tab, read when the view mounts. A
     * tab restored when the page opened, or shown because no tab is selected, takes
     * neither the shell from another view nor input from another shell. It waits until
     * it is selected.
     */
    readonly take: boolean;
    readonly label: string;
    /** How long the terminal host waits without use before it locks a shell. */
    readonly idleSeconds: number | undefined;
    readonly onReady: (ready: TerminalReady) => void;
    /** Another view of this sign-in took input from this shell. Return whether this
     * view takes it back.
     */
    readonly onSwitched: (view: string) => boolean;
    readonly ref?: Ref<TerminalHandle>;
}) {
    const identity = useIdentityClient();
    const container = useRef<HTMLDivElement>(null);
    const controller = useRef<TerminalController>(null);
    const [status, setStatus] = useState<TerminalStatus>({
        phase: "connecting",
        resuming: session !== undefined,
    });
    const attached = useEffectEvent(onReady);
    const switched = useEffectEvent(onSwitched);
    // Selecting the tab later attaches through activate, not through a new controller.
    const chosen = useEffectEvent(() => take);
    useImperativeHandle(
        ref,
        () => ({
            activate: () => controller.current?.activate(),
            focus: () => controller.current?.focus(),
            close: () => controller.current?.close() ?? closeTerminal(session),
            view: () => controller.current?.view,
        }),
        [session]
    );
    useEffect(() => {
        const element = container.current;
        if (!element) return;
        const instance = new TerminalController(
            element,
            identity,
            { target, session, take: chosen() },
            {
                status: setStatus,
                ready: (ready) => attached(ready),
                switched: (view) => switched(view),
            }
        );
        controller.current = instance;
        return () => {
            controller.current = null;
            instance.dispose();
        };
    }, [identity, target, session]);
    let message: string;
    let action: string | undefined;
    switch (status.phase) {
        case "connecting": {
            message = status.resuming
                ? "Reconnecting to the shell…"
                : `Opening a shell on ${label}…`;
            break;
        }
        case "paused": {
            message = status.message;
            action = "Resume shell";
            break;
        }
        case "ended": {
            message = status.message;
            action = status.started ? "Open new shell" : "Try again";
            break;
        }
        case "locked":
        case "live": {
            message = "";
        }
    }
    return (
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-b-lg border border-primary-700 bg-primary-900">
            <div className="relative min-h-0 flex-1">
                <div
                    ref={container}
                    inert={status.phase === "locked"}
                    data-terminal-live={status.phase === "live" || undefined}
                    className="absolute inset-2"
                />
                {status.phase === "locked" && (
                    <div className="absolute inset-0 flex items-center-safe justify-center overflow-auto bg-primary-900 p-4">
                        <EmptyState
                            icon={Lock}
                            title="Terminal locked"
                            description={`This shell was not used for ${idleTime(idleSeconds)}. It is still running. Verify your identity to continue.`}
                            action={
                                <Button
                                    icon={LockOpen}
                                    size="sm"
                                    onClick={() => controller.current?.resume()}
                                >
                                    Unlock
                                </Button>
                            }
                        />
                    </div>
                )}
            </div>
            {status.phase === "live" && (
                <TerminalTools container={container} controller={controller} />
            )}
            {status.phase !== "live" && status.phase !== "locked" && (
                <div className="flex shrink-0 flex-wrap items-center justify-between gap-x-3 gap-y-2 border-t border-primary-700 bg-primary-800 px-3 py-2">
                    <output className="min-w-0 text-sm wrap-anywhere text-primary-200">
                        {message}
                    </output>
                    {action && (
                        <Button
                            variant="secondary"
                            icon={RefreshCw}
                            size="sm"
                            onClick={() => {
                                if (status.phase === "paused")
                                    controller.current?.resume();
                                else controller.current?.reopen();
                            }}
                        >
                            {action}
                        </Button>
                    )}
                </div>
            )}
        </div>
    );
}
