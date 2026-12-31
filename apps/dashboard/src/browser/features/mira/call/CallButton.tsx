import { IconButton } from "@homelab/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Phone } from "lucide-react";
import { useContext } from "react";

import { useIdentityClient } from "../../../identity/IdentityClientContext";
import { voiceModels } from "../voiceModels";
import { CallContext } from "./callContext";
import { LiveCall } from "./liveCall";

/** Start a call from the phone button, preparing a new chat only when needed.
 * @returns A call action for an existing chat or a new conversation draft.
 */
export function CallButton({
    chat,
    onPrepare,
    disabled = false,
}: {
    readonly chat: { id: string; title: string };
    readonly onPrepare?: () => Promise<void>;
    readonly disabled?: boolean;
}) {
    const { call, open } = useContext(CallContext);
    const queries = useQueryClient();
    const identity = useIdentityClient();
    const catalog = useQuery(voiceModels);
    if (call) return null;
    let issue;
    if (!navigator.mediaDevices?.getUserMedia || typeof RTCPeerConnection === "undefined")
        issue = "Calls need a secure browser with microphone access.";
    else if (catalog.data?.configured === false)
        issue = "OpenAI voice is not configured.";
    async function prepare() {
        try {
            if (onPrepare) await onPrepare();
        } catch {
            // The original composer displays the draft preparation error.
            return;
        }
        open(new LiveCall(chat, identity, queries));
    }
    return (
        <IconButton
            icon={Phone}
            label={issue ?? "Call Mira"}
            className="text-accent-300 actionable:hover:bg-accent-400/12 actionable:hover:text-accent-200"
            disabled={disabled || !!issue}
            onClick={() => void prepare()}
        />
    );
}
