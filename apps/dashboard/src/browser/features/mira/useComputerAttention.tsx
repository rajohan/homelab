import type { MiraRun } from "@homelab/contracts/mira";
import { Badge, ErrorNotice } from "@homelab/ui";
import { Monitor, Square } from "lucide-react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { ATTENTION_PRIORITY, type AttentionItem } from "./attention";
import { AttentionIcon } from "./AttentionIcon";
import { accessStatusTone } from "./statusTone";
import {
    computerAccessLabel,
    computerScopeLabel,
    useComputerAccess,
} from "./useComputerAccess";

/**
 * Keep a pending or shared computer, and its direct stop, in the attention slot while Mira
 * waits for it or holds it.
 * @param run - The conversation's current run.
 * @param waiting - Whether Mira waits for the operator to share the PC.
 * @param onManage - Open the computer access dialog.
 * @returns The item for the attention slot, while there is one.
 */
export function useComputerAttention(
    run: MiraRun | null,
    waiting: boolean,
    onManage: () => void
): AttentionItem[] {
    const { access, fresh } = useComputerAccess(run);
    const stop = useOperation((id: string, signal) =>
        api.mira.computers.access.stop.mutate({ id }, { signal })
    );
    const stoppable = access && !["stopped", "expired"].includes(access.state);
    if (!waiting && !stoppable) return [];
    const label = computerAccessLabel(access, run, fresh);
    const shared = label === "View only" || label === "Control";
    let description = "Computer access could not be verified.";
    if (!stoppable && waiting) description = "Mira is waiting for you to share your PC.";
    else if (label === "Awaiting local approval")
        description = "Approve the request on your PC.";
    else if (shared)
        description = access?.keepOpen
            ? "Shared between replies in this chat."
            : "Shared with Mira.";
    else if (label === "Unavailable") description = "Computer access is unavailable.";
    const actions: AttentionItem["actions"][number][] = [];
    if (stoppable)
        actions.push({
            label: "Stop access",
            icon: Square,
            variant: "secondary",
            busy: stop.isPending,
            busyLabel: "Stopping access…",
            onClick: () => stop.mutate(access.id),
        });
    actions.push({
        label: stoppable ? "Manage access" : "Share computer",
        icon: Monitor,
        onClick: onManage,
    });
    return [
        {
            id: "computer",
            priority: ATTENTION_PRIORITY.computer,
            title: stoppable ? computerScopeLabel(access.scope) : "Computer access",
            line: description,
            picture: <AttentionIcon icon={Monitor} tone={shared ? "info" : "warning"} />,
            body: (
                <>
                    <p className="flex flex-wrap items-center gap-2 text-sm text-primary-300">
                        <Badge tone={accessStatusTone(label)}>{label}</Badge>
                        {description}
                    </p>
                    {stop.error && <ErrorNotice error={stop.error} />}
                </>
            ),
            actions,
        },
    ];
}
