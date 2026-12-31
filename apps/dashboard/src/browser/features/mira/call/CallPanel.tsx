import { Button } from "@homelab/ui";
import { MicOff, RotateCcw, Volume2 } from "lucide-react";
import { useContext, useSyncExternalStore } from "react";

import { CallCard } from "./CallCard";
import { CallContext } from "./callContext";
import { CallControls } from "./CallControls";
import { callTime } from "./callTime";
import { CallVideoPreview } from "./CallVideoPreview";
import { CallWave } from "./CallWave";
import type { CallState, LiveCall } from "./liveCall";

function callLabel(state: CallState) {
    if (state.phase === "connecting" || state.phase === "ready") return "Connecting…";
    if (state.phase === "ending") return "Ending call…";
    if (state.phase === "ended") return "Call ended";
    if (state.capturing) return "Waiting for permission…";
    if (state.sharing?.source === "screen") return "Sharing screen";
    if (state.sharing) return "Video call";
    return "Voice call";
}

/** Show the same ongoing call under the chat header or inside the corner window.
 * @returns Media, task status and recovery controls bound to the original chat.
 */
export function CallPanel({
    call,
    compact = false,
}: {
    readonly call: LiveCall;
    readonly compact?: boolean;
}) {
    const { dismiss } = useContext(CallContext);
    const state = useSyncExternalStore(call.subscribe, call.snapshot);
    const live = state.phase === "live";
    const ended = state.phase === "ended";
    return (
        <section
            className="mira-call"
            data-compact={compact || undefined}
            data-prompt={!!state.card || undefined}
            aria-label="Call Mira"
        >
            <div className="mira-call-body">
                <div className="mira-call-now">
                    {state.sharing ? (
                        <CallVideoPreview
                            key={state.sharing.source}
                            call={call}
                            sharing={state.sharing}
                            compact={compact}
                        />
                    ) : (
                        <span
                            className="mira-call-pulse"
                            data-connecting={state.phase === "connecting" || undefined}
                        >
                            {state.muted ? (
                                <MicOff aria-hidden="true" size={21} />
                            ) : (
                                <CallWave call={call} />
                            )}
                        </span>
                    )}
                    <div className="flex min-w-0 flex-col gap-y-0.5">
                        <div className="mira-call-label flex flex-wrap items-baseline gap-x-2 text-sm font-semibold text-primary-50">
                            <span>{callLabel(state)}</span>
                            {state.sharing && (
                                <span className="mira-call-source">
                                    {state.sharing.source === "camera"
                                        ? "Camera"
                                        : "Screen"}
                                </span>
                            )}
                            {state.startedAt > 0 && (
                                <span className="font-normal text-primary-300 tabular-nums">
                                    {callTime(state.seconds)}
                                </span>
                            )}
                        </div>
                        {state.muted && live && (
                            <span className="mira-call-muted text-xs text-amber-300">
                                Microphone muted
                            </span>
                        )}
                        {state.work && live && (
                            <output className="text-xs text-accent-300">
                                {state.work}
                            </output>
                        )}
                    </div>
                </div>
                {(live || state.phase === "connecting") && (
                    <CallControls call={call} state={state} />
                )}
                {state.audioBlocked && live && (
                    <Button size="sm" icon={Volume2} onClick={() => void call.play()}>
                        Enable audio
                    </Button>
                )}
                {state.error && (
                    <output className="basis-full text-sm wrap-anywhere text-amber-300">
                        {state.error}
                    </output>
                )}
                {state.noteFailed && (
                    <output className="basis-full text-sm text-amber-300">
                        {ended
                            ? "Some spoken messages could not be saved."
                            : "Saving messages is delayed."}
                    </output>
                )}
                {ended && (
                    <div className="flex flex-wrap justify-end gap-2">
                        {state.noteFailed && (
                            <Button
                                icon={RotateCcw}
                                size="sm"
                                onClick={() => void call.retrySave()}
                            >
                                Retry save
                            </Button>
                        )}
                        <Button variant="secondary" size="sm" onClick={dismiss}>
                            {state.noteFailed ? "Discard unsaved text" : "Close"}
                        </Button>
                    </div>
                )}
            </div>
            {live && state.card && (
                <CallCard key={state.card.proposal.id} card={state.card} />
            )}
        </section>
    );
}
