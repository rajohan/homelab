import { Monitor } from "lucide-react";

import { ATTENTION_PRIORITY, type AttentionItem } from "./attention";
import { AttentionIcon } from "./AttentionIcon";
import type { ComputerSharing } from "./useComputerAccess";

/** Reserve the composer for invitations that still need the operator.
 * @param sharing - Shared status from the current chat.
 * @param waiting - Whether Mira is waiting for a PC.
 * @param onManage - Open the computer picker or current request.
 * @returns A prompt only while selection or local consent is needed.
 */
export function computerAttention(
    sharing: ComputerSharing,
    waiting: boolean,
    onManage: () => void
): AttentionItem[] {
    const { stoppable, status } = sharing;
    if (stoppable?.state === "active" || (!waiting && stoppable?.state !== "pending"))
        return [];
    const help = stoppable
        ? "Check the connection to your computer."
        : "Choose what to share with Mira.";
    const pending = status === "Awaiting local approval";
    const line = pending ? "Review the request in the Windows app." : help;
    return [
        {
            id: "computer",
            priority: ATTENTION_PRIORITY.computer,
            title: pending ? "Approve on your PC" : "Computer access",
            line,
            body: <p className="text-sm text-primary-300">{line}</p>,
            picture: <AttentionIcon icon={Monitor} tone="warning" />,
            actions: [
                {
                    label: stoppable ? "Details" : "Share computer",
                    variant: stoppable ? "secondary" : "primary",
                    icon: Monitor,
                    onClick: onManage,
                },
            ],
        },
    ];
}
