import { Link } from "@tanstack/react-router";
import type { LucideIcon } from "lucide-react";

import { UnreadBadge } from "../features/mira/UnreadBadge";
import { unreadCount } from "../features/mira/unreadCount";

/**
 * Render a dashboard navigation link with accessible active-page feedback.
 * @returns The component's rendered content for its current state.
 */
export function NavigationLink({
    to,
    label,
    icon: Icon,
    onNavigate,
    compact = false,
    unread = 0,
}: {
    readonly to:
        | "/"
        | "/settings"
        | "/infrastructure"
        | "/jobs"
        | "/logs"
        | "/mira"
        | "/tasks"
        | "/calendar"
        | "/reports"
        | "/files"
        | "/mira-automations"
        | "/applications"
        | "/alerts"
        | "/backups"
        | "/updates"
        | "/terminal";
    readonly label: string;
    readonly compact?: boolean;
    readonly icon: LucideIcon;
    readonly onNavigate?: (() => void) | undefined;
    /** Unread messages behind the link, shown as a badge: beside the label, or on the
     * icon's corner when only the icon shows. */
    readonly unread?: number;
}) {
    return (
        <Link
            to={to}
            title={compact ? label : undefined}
            onClick={onNavigate}
            activeOptions={{ exact: to === "/" }}
            activeProps={{ "aria-current": "page" }}
            className="flex min-h-11 items-center gap-3 rounded-md px-3 py-2.5 text-sm font-medium text-primary-300 transition-colors hover:bg-primary-800 hover:text-primary-50 focus-visible:ring-2 focus-visible:ring-accent-300 focus-visible:outline-none aria-[current=page]:bg-accent-900/70 aria-[current=page]:font-semibold aria-[current=page]:text-accent-200 motion-reduce:transition-none"
        >
            <span className="relative flex shrink-0">
                <Icon size={19} aria-hidden="true" />
                {compact && (
                    <UnreadBadge count={unread} corner={{ ring: "ring-primary-900" }} />
                )}
            </span>
            <span className={compact ? "sr-only" : "min-w-0 flex-1 truncate"}>
                {label}
                {unread > 0 && (
                    <span className="sr-only">, {unreadCount(unread)} unread</span>
                )}
            </span>
            {!compact && <UnreadBadge count={unread} />}
        </Link>
    );
}
