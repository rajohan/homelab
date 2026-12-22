import {
    Archive,
    BellRing,
    BookOpen,
    CalendarDays,
    Clock,
    Files,
    FileText,
    LayoutDashboard,
    ListChecks,
    ListTodo,
    Mail,
    MessageSquare,
    PackageCheck,
    ScrollText,
    Server,
    Settings,
    SquareTerminal,
} from "lucide-react";

/** Shared paths, labels and icons in main menu order. */
export const navigationGroups = [
    [
        ["/", "Overview", LayoutDashboard],
        ["/mira", "Chat", MessageSquare],
        ["/mail", "Mail", Mail],
        ["/tasks", "Tasks", ListTodo],
        ["/calendar", "Calendar", CalendarDays],
        ["/reports", "Reports", FileText],
        ["/knowledge", "Knowledge", BookOpen],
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

export type NavigationPath = (typeof navigationGroups)[number][number][0];

const sections = navigationGroups.flat();

/**
 * Look up the top-level link for a dashboard URL, including nested chats and reports.
 * @param pathname - Current router path without a query string or fragment.
 * @returns The matching menu entry or undefined for an unknown section.
 */
export function navigationSection(pathname: string) {
    const section = `/${pathname.split("/")[1] ?? ""}`;
    return sections.find(([path]) => path === section);
}
