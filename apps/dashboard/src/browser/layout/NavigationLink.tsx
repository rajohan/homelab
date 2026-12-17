import { Link } from "@tanstack/react-router";
import type { LucideIcon } from "lucide-react";

import { UnreadBadge } from "../features/mira/UnreadBadge";
import { unreadCount } from "../features/mira/unreadCount";
import type { NavigationPath } from "./navigation";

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
    readonly to: NavigationPath;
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
            className={`navigation-item relative flex min-h-11 items-center gap-3 rounded-lg py-2 text-sm font-medium text-primary-300 transition-colors hover:bg-primary-800 hover:text-primary-50 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 aria-[current=page]:active-view aria-[current=page]:font-semibold motion-reduce:transition-none pointer-fine:min-h-10 ${compact ? "justify-center" : "px-3"}`}
        >
            <span className="relative flex shrink-0">
                <Icon size={18} strokeWidth={1.75} aria-hidden="true" />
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
