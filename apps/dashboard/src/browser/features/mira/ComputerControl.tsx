import { IconButton, isCancellation } from "@homelab/ui";
import { Eye, Monitor, MonitorStop, MousePointer2 } from "lucide-react";

import { computerScopeLabel, type ComputerSharing } from "./useComputerAccess";

/** Keep sharing and a direct stop reachable without obscuring a question or approval.
 * @returns The current PC permission, or a compact picker when there is no actions menu.
 */
export function ComputerControl({
    sharing,
    onManage,
    showPicker = false,
}: {
    readonly sharing: ComputerSharing;
    readonly onManage: () => void;
    readonly showPicker?: boolean;
}) {
    const { stoppable, status, stop } = sharing;
    if (!stoppable && !showPicker) return null;
    const active = status === "View only" || status === "Control";
    let color = "text-primary-300";
    if (stoppable)
        color = active
            ? "bg-accent-400/10 text-accent-300"
            : "bg-amber-400/10 text-amber-300";
    const issue = status === "Awaiting local approval" ? "Pending" : "Check access";
    const label = stoppable
        ? `Computer access · ${computerScopeLabel(stoppable.scope)} · ${status}`
        : "Computer access";
    const mode = status === "Control" ? MousePointer2 : Eye;
    const Icon = active ? mode : Monitor;
    const stopLabel = stoppable?.state === "pending" ? "Cancel request" : "Stop access";
    return (
        <div className="ms-auto flex shrink-0 items-center gap-1.5">
            <button
                type="button"
                aria-label={label}
                aria-haspopup="dialog"
                title={label}
                onClick={onManage}
                className={`inline-flex h-9 min-w-9 cursor-pointer items-center justify-center gap-1.5 rounded-lg px-2 text-xs font-semibold transition-colors hover:bg-white/8 focus-visible:outline-2 focus-visible:outline-accent-300 motion-reduce:transition-none ${color}`}
            >
                <Icon size={17} aria-hidden="true" />
                {stoppable && (
                    <span className="hidden @min-[25rem]/chat-tools:inline">
                        {active ? status : issue}
                    </span>
                )}
            </button>
            {stoppable && (
                <IconButton
                    icon={MonitorStop}
                    label={stopLabel}
                    variant="stop"
                    busy={stop.isPending}
                    busyLabel="Stopping access…"
                    className="size-9 rounded-lg [&>svg]:size-4.5 [&>svg]:fill-none"
                    onClick={() =>
                        stop.mutate(stoppable.id, {
                            onError: (error) => {
                                if (!isCancellation(error)) onManage();
                            },
                        })
                    }
                />
            )}
        </div>
    );
}
