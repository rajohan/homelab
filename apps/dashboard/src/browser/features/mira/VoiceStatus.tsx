import { ActionGroup, Button, Notice } from "@homelab/ui";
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
            className="mx-3 my-2 flex shrink-0 flex-wrap items-center gap-3"
        >
            <div className="min-w-0 flex-1 basis-48 space-y-2">
                {error && <Notice tone="danger">{error}</Notice>}
                {pending > 0 && (
                    <p className="text-sm text-primary-300">
                        {pending} {pending === 1 ? "transcript" : "transcripts"} waiting
                        to send
                    </p>
                )}
            </div>
            <ActionGroup
                className="max-w-full flex-1 basis-80"
                align="start"
                stretch={false}
            >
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
                <Button
                    icon={RotateCw}
                    size="sm"
                    variant="primary"
                    onClick={() => voice.retry()}
                >
                    Retry voice
                </Button>
            </ActionGroup>
        </div>
    );
}
