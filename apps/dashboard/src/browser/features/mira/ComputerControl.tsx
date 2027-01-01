import { IconButton } from "@homelab/ui";
import { MonitorStop } from "lucide-react";

import { computerScopeLabel, type ComputerSharing } from "./useComputerAccess";

/** Keep a local stop within reach without adding setup controls to the conversation.
 * @returns The current PC sharing status and stop action, or nothing when idle.
 */
export function ComputerControl({ sharing }: { readonly sharing: ComputerSharing }) {
    const { stoppable, status, stop } = sharing;
    if (!stoppable) return null;
    const label = stop.isError
        ? "Stop failed. Retry or stop in the Windows app."
        : `Stop computer use · ${computerScopeLabel(stoppable.scope)} · ${status}`;
    return (
        <div className="ms-auto flex shrink-0 items-center gap-1.5">
            <span className="hidden text-xs font-semibold text-accent-300 @min-[30rem]/chat-tools:inline">
                {status === "Control" ? "Using PC" : status}
            </span>
            <IconButton
                icon={MonitorStop}
                label={label}
                variant="stop"
                busy={stop.isPending}
                busyLabel="Stopping access…"
                className="size-9 rounded-lg [&>svg]:size-4.5 [&>svg]:fill-none"
                onClick={() => stop.mutate(stoppable.id)}
            />
        </div>
    );
}
