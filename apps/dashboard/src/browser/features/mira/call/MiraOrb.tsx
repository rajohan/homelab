import { useQueryClient } from "@tanstack/react-query";
import { ChevronDown, MicOff, Phone, PhoneOff } from "lucide-react";
import { type Ref, useSyncExternalStore } from "react";

import { MIRA } from "../agentAppearance";
import { lastChat } from "../lastChat";
import { useUnreadTotals } from "../useUnreadTotals";
import { CallWave } from "./CallWave";
import type { LiveCall } from "./liveCall";

const empty = () => null;
const noCall = () => empty;

/** Reuse chat unread polling so the closed launcher never reads a message or marks it seen.
 * @returns A single, labelled button with a quiet progress ring, question badge or live meter.
 */
export function MiraOrb({
    call,
    open,
    onToggle,
    button,
}: {
    readonly call: LiveCall | undefined;
    readonly open: boolean;
    readonly onToggle: () => void;
    readonly button: Ref<HTMLButtonElement>;
}) {
    const client = useQueryClient();
    const totals = useUnreadTotals().data;
    const state = useSyncExternalStore(
        call?.subscribe ?? noCall,
        call?.snapshot ?? empty
    );
    const id = call?.id ?? lastChat(client);
    const question = !!id && totals?.waiting.includes(id);
    const working = !!id && totals?.working.includes(id);
    const live = state?.phase === "live";
    let label = "Open Mira chat";
    let icon = <MIRA.icon />;
    if (open) {
        label = "Minimize Mira";
        icon = <ChevronDown />;
    } else if (call && live) {
        label = state.muted
            ? "Show call with Mira, microphone muted"
            : "Show call with Mira";
        icon = state.muted ? <MicOff /> : <CallWave call={call} />;
    } else if (call) {
        label = "Show call details";
        icon = state?.phase === "ended" ? <PhoneOff /> : <Phone />;
    } else if (question) label = "Open Mira chat, reply needed";
    else if (working) label = "Open Mira chat, working";
    let status = "idle";
    if (call) status = "call";
    else if (question) status = "waiting";
    else if (working) status = "working";
    const source = state?.sharing?.source;
    const description = source === "screen" ? "Sharing screen" : "Camera on";
    return (
        <>
            {call && !open && (source || state?.capturing) && (
                <div className="mira-share-stop">
                    <span role="alert" className="min-w-0 text-sm font-medium">
                        {source ? description : "Waiting to share"}
                    </span>
                    <button
                        type="button"
                        className="rounded-full bg-red-500/15 px-3 py-2 text-sm font-semibold text-red-200 hover:bg-red-500/25 focus-visible:outline-2 focus-visible:outline-red-300"
                        aria-label={source ? "Stop sharing" : "Cancel sharing"}
                        onClick={() => call.stopSharing()}
                    >
                        {source ? "Stop" : "Cancel"}
                    </button>
                </div>
            )}
            <button
                ref={button}
                type="button"
                className="mira-orb"
                data-state={status}
                aria-expanded={open}
                aria-controls={open ? "mira-shortcut" : undefined}
                aria-label={label}
                title={label}
                onClick={onToggle}
            >
                <span className="mira-orb-core" aria-hidden="true">
                    {icon}
                </span>
                {!open && (question || state?.noteFailed) && (
                    <span className="mira-orb-question" aria-hidden="true">
                        {question ? "?" : "!"}
                    </span>
                )}
            </button>
        </>
    );
}
