import { ActionGroup, Button } from "@homelab/ui";
import { RotateCw, Trash2 } from "lucide-react";
import type { RefObject } from "react";

import type { MiraVoiceConnection } from "./voiceConnection";

/** Show audio recovery controls alongside the conversation's connection notices.
 * @param props - The live transport and the pending count or actionable error from its subscription.
 * @returns A notice while a recording or its delivery needs attention.
 */
export function VoiceStatus({
    voice,
    error,
    pending,
    returnFocus,
}: {
    readonly voice: MiraVoiceConnection;
    readonly error: string;
    readonly pending: number;
    readonly returnFocus: RefObject<HTMLButtonElement | null>;
}) {
    function notice(node: HTMLDivElement | null) {
        if (!node) return;
        return () => {
            if (!node.contains(document.activeElement)) return;
            queueMicrotask(() => {
                if (!node.isConnected && document.activeElement === document.body)
                    returnFocus.current?.focus({ preventScroll: true });
            });
        };
    }
    if (!error && pending === 0) return null;
    return (
        <div
            ref={notice}
            className="mx-3 my-2 flex shrink-0 flex-wrap items-center gap-2 rounded-lg border border-primary-700 bg-surface-card px-3 py-2"
        >
            <div className="min-w-0 flex-1 basis-48">
                {error && (
                    <p
                        role="alert"
                        className="min-w-0 text-sm wrap-anywhere text-red-300"
                    >
                        {error}
                    </p>
                )}
                {pending > 0 && (
                    <span className="text-sm text-primary-300">
                        {pending} {pending === 1 ? "transcript" : "transcripts"} waiting
                        to send
                    </span>
                )}
            </div>
            <ActionGroup
                className="max-w-full flex-1 basis-80"
                align="start"
                stretch={false}
            >
                <Button
                    icon={RotateCw}
                    size="sm"
                    variant="secondary"
                    onClick={() => voice.retry()}
                >
                    Retry voice
                </Button>
                {pending > 0 && (
                    <Button
                        icon={Trash2}
                        size="sm"
                        variant="danger"
                        onClick={() => voice.discardPending()}
                    >
                        Discard unsent
                    </Button>
                )}
            </ActionGroup>
        </div>
    );
}
