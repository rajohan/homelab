import { IconButton } from "@homelab/ui";
import {
    Mic,
    MicOff,
    MonitorUp,
    PhoneOff,
    ScreenShareOff,
    Video,
    VideoOff,
} from "lucide-react";

import type { CallState, LiveCall } from "./liveCall";

/** Explicit camera and screen controls share one sender and never capture system sound.
 * @returns Call controls that keep hang-up available during connection and capture.
 */
export function CallControls({
    call,
    state,
}: {
    readonly call: LiveCall;
    readonly state: CallState;
}) {
    const live = state.phase === "live";
    const active = state.capturing ?? state.sharing?.source;
    const camera = active === "camera";
    const screen = active === "screen";
    return (
        <fieldset className="mira-call-controls" aria-label="Call controls">
            {live && (
                <>
                    <IconButton
                        label={state.muted ? "Unmute microphone" : "Mute microphone"}
                        icon={state.muted ? MicOff : Mic}
                        onClick={() => call.mute()}
                        aria-pressed={state.muted}
                    />
                    {state.videoAvailable && (
                        <>
                            <IconButton
                                label={camera ? "Stop camera" : "Share camera"}
                                icon={camera ? VideoOff : Video}
                                onClick={() => call.share("camera")}
                                aria-pressed={camera}
                            />
                            {typeof navigator.mediaDevices?.getDisplayMedia ===
                                "function" && (
                                <IconButton
                                    label={
                                        screen ? "Stop sharing screen" : "Share screen"
                                    }
                                    icon={screen ? ScreenShareOff : MonitorUp}
                                    onClick={() => call.share("screen")}
                                    aria-pressed={screen}
                                />
                            )}
                        </>
                    )}
                </>
            )}
            <IconButton
                className="mira-hang-up"
                label="End call"
                icon={PhoneOff}
                onClick={() => call.hangUp()}
            />
        </fieldset>
    );
}
