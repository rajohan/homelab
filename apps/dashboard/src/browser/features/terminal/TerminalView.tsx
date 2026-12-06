import { Button } from "@homelab/ui";
import { RefreshCw } from "lucide-react";
import {
    type Ref,
    useEffect,
    useEffectEvent,
    useImperativeHandle,
    useRef,
    useState,
} from "react";

import { useIdentityClient } from "../../identity/IdentityClientContext";
import type { TerminalReady } from "./terminalConnection";
import { TerminalController, type TerminalStatus } from "./terminalController";

export interface TerminalHandle {
    /** Give the shell input after the operator selected it. */
    readonly activate: () => void;
    readonly focus: () => void;
}

/** Show one shell in xterm.js and keep it attached across brief disconnects.
 * @returns The terminal with its connection status and recovery action.
 */
export function TerminalView({
    target,
    session,
    take,
    label,
    onReady,
    ref,
}: {
    readonly target: string;
    /** A running shell to resume instead of opening a new one. */
    readonly session: string | undefined;
    /** Whether the operator chose that shell. A shell restored when the page opened
     * does not take it from another view, and waits until it is selected.
     */
    readonly take: boolean;
    readonly label: string;
    readonly onReady: (ready: TerminalReady) => void;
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
    useImperativeHandle(
        ref,
        () => ({
            activate: () => controller.current?.activate(),
            focus: () => controller.current?.focus(),
        }),
        []
    );
    useEffect(() => {
        const element = container.current;
        if (!element) return;
        const instance = new TerminalController(
            element,
            identity,
            { target, session, take },
            { status: setStatus, ready: (ready) => attached(ready) }
        );
        controller.current = instance;
        return () => {
            controller.current = null;
            instance.dispose();
        };
    }, [identity, target, session, take]);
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
        case "live": {
            message = "";
        }
    }
    return (
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-b-lg border border-primary-700 bg-primary-900">
            <div className="relative min-h-0 flex-1">
                <div ref={container} className="absolute inset-2" />
            </div>
            {status.phase !== "live" && (
                <div className="flex shrink-0 flex-wrap items-center justify-between gap-x-3 gap-y-2 border-t border-primary-700 bg-primary-800 px-3 py-2">
                    <output className="min-w-0 text-sm text-primary-200">
                        {message}
                    </output>
                    {action && (
                        <Button
                            variant="secondary"
                            size="sm"
                            onClick={() => {
                                if (status.phase === "paused")
                                    controller.current?.resume();
                                else controller.current?.reopen();
                            }}
                        >
                            <RefreshCw size={14} aria-hidden="true" />
                            {action}
                        </Button>
                    )}
                </div>
            )}
        </div>
    );
}
