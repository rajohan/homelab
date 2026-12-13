import { Brand, IconButton } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import {
    Archive,
    BellRing,
    CalendarDays,
    Clock,
    Files,
    FileText,
    LayoutDashboard,
    ListChecks,
    ListTodo,
    MessageSquare,
    PackageCheck,
    ScrollText,
    Server,
    Settings,
    SquareTerminal,
    X,
} from "lucide-react";

import { useUnreadTotals } from "../features/mira/useUnreadTotals";
import { NavigationLink } from "./NavigationLink";

const navigationGroups = [
    [
        ["/", "Overview", LayoutDashboard],
        ["/mira", "Chat", MessageSquare],
        ["/tasks", "Tasks", ListTodo],
        ["/calendar", "Calendar", CalendarDays],
        ["/reports", "Reports", FileText],
        ["/files", "Files", Files],
        ["/mira-automations", "Automations", Clock],
    ],
    [
        ["/infrastructure", "Infrastructure", Server],
        ["/jobs", "Jobs", ListChecks],
        ["/logs", "Logs", ScrollText],
        ["/alerts", "Incidents", BellRing],
        ["/backups", "Backups", Archive],
        ["/updates", "Updates", PackageCheck],
        ["/terminal", "Terminal", SquareTerminal],
    ],
    [["/settings", "Settings", Settings]],
] as const;

/**
 * Render shared desktop and mobile navigation with optional close callbacks.
 * @returns The component's rendered content for its current state.
 */
export function Sidebar({
    onClose,
    onNavigate,
    compact = false,
}: {
    readonly compact?: boolean;
    readonly onClose?: (() => void) | undefined;
    readonly onNavigate?: (() => void) | undefined;
}) {
    const unread = useUnreadTotals().data?.total ?? 0;
    return (
        <>
            <div
                className={`h-shell-header flex shrink-0 items-center gap-2 border-b border-primary-700 ${compact ? "justify-center px-2" : "justify-between px-5"}`}
            >
                <Link
                    to="/"
                    aria-label="Homelab overview"
                    onClick={onNavigate}
                    className="inline-flex min-h-11 min-w-11 items-center justify-center rounded focus-visible:outline-2 focus-visible:outline-accent-300"
                >
                    <Brand compact={compact} size="sm" />
                </Link>
                {onClose && (
                    <IconButton
                        icon={X}
                        label="Close navigation menu"
                        onClick={onClose}
                    />
                )}
            </div>
            <nav
                className="min-h-0 flex-1 divide-y divide-primary-700 overflow-y-auto px-3"
                aria-label="Main navigation"
            >
                {navigationGroups.map((group) => (
                    <div className="grid gap-0.5 py-3" key={group[0][0]}>
                        {group.map(([to, label, icon]) => (
                            <NavigationLink
                                key={to}
                                to={to}
                                label={label}
                                icon={icon}
                                onNavigate={onNavigate}
                                compact={compact}
                                unread={to === "/mira" ? unread : 0}
                            />
                        ))}
                    </div>
                ))}
            </nav>
        </>
    );
}
