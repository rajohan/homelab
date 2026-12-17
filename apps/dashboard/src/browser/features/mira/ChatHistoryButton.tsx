import { Button } from "@homelab/ui";
import type { LucideIcon } from "lucide-react";
import type { Ref } from "react";

import { UnreadBadge } from "./UnreadBadge";
import { unreadCount } from "./unreadCount";
import { useUnreadTotals } from "./useUnreadTotals";

/** Keep the unread total available while the conversation list is out of view.
 * @param props - The action that opens history for the current layout.
 * @returns A history toggle with a visual and spoken count.
 */
export function ChatHistoryButton({
    ref,
    label,
    icon: Icon,
    className,
    onClick,
}: {
    readonly ref?: Ref<HTMLButtonElement>;
    readonly label: string;
    readonly icon: LucideIcon;
    readonly className: string;
    readonly onClick: () => void;
}) {
    const unread = useUnreadTotals().data?.total ?? 0;
    const description =
        unread > 0 ? label + ", " + unreadCount(unread) + " unread" : label;
    return (
        <Button
            ref={ref}
            variant="ghost"
            className={`size-11 shrink-0 p-0 ${className}`}
            title={description}
            aria-label={description}
            aria-expanded={false}
            onClick={onClick}
        >
            <span className="relative inline-flex">
                <Icon size={20} aria-hidden="true" />
                <UnreadBadge count={unread} corner={{ ring: "ring-surface-panel" }} />
            </span>
        </Button>
    );
}
