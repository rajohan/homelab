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
    const query = useComputerAccess(run);
    const access = query.data?.[0];
    const stop = useOperation((id: string, signal) =>
        api.mira.computers.access.stop.mutate({ id }, { signal })
    );
    const stoppable = access && !["stopped", "expired"].includes(access.state);
    if (!waiting && !stoppable) return [];
    const fresh = query.fresh;
    const label = computerAccessLabel(access, run, fresh);
    let description = "Shared with Mira.";
    if (access?.state === "pending" && fresh)
        description = "Approve the request on your PC.";
    else if (access?.state === "active" && fresh && access.keepOpen)
        description = "Shared between replies in this chat.";
    else if (waiting && !stoppable)
        description = "Mira is waiting for you to share your PC.";
    const shared = access?.state === "active" && fresh;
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
