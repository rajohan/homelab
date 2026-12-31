import { Popover } from "@homelab/ui";
import { useQueryClient } from "@tanstack/react-query";
import { Phone } from "lucide-react";
import { useContext } from "react";

import { useIdentityClient } from "../../../identity/IdentityClientContext";
import { CallContext } from "./callContext";
import { CallSetup } from "./CallSetup";
import { LiveCall } from "./liveCall";

/** Invite the user to call without requesting microphone access until they confirm.
 * @returns A call action for an existing chat or a new conversation draft.
 */
export function CallButton({
    chat,
    hasHistory = false,
    onPrepare,
    disabled = false,
}: {
    readonly chat: { id: string; title: string };
    readonly hasHistory?: boolean;
    readonly onPrepare?: () => Promise<void>;
    readonly disabled?: boolean;
}) {
    const { call, open } = useContext(CallContext);
    const queries = useQueryClient();
    const identity = useIdentityClient();
    if (call) return null;
    async function prepare(save: boolean, history: boolean) {
        try {
            if (onPrepare) await onPrepare();
        } catch {
            // The original composer displays the draft preparation error.
            return;
        }
        open({ call: new LiveCall(chat, identity, queries), save, history });
    }
    return (
        <Popover
            trigger={<Phone size={18} aria-hidden="true" />}
            label="Call Mira"
            layout="inset"
            focus
            panelClassName="p-0 sm:max-w-72 sm:p-0"
            triggerClassName="text-accent-300 actionable:hover:bg-accent-400/12 actionable:hover:text-accent-200 aria-expanded:bg-accent-400/12"
            disabled={disabled}
        >
            {({ close }) => (
                <CallSetup
                    close={close}
                    hasHistory={hasHistory}
                    start={(save, history) => void prepare(save, history)}
                />
            )}
        </Popover>
    );
}
