import { OpenArrow } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import {
    Activity,
    Boxes,
    DatabaseBackup,
    ListChecks,
    type LucideIcon,
    RotateCw,
    Server,
    Settings2,
    ShieldAlert,
    TriangleAlert,
} from "lucide-react";
import type { ReactNode } from "react";

import type { Priority } from "./overviewPriority";

const sections: Readonly<Partial<Record<string, LucideIcon>>> = {
    services: Activity,
    applications: Boxes,
    maintenance: RotateCw,
    configuration: Settings2,
};
const destinations = {
    "/alerts": TriangleAlert,
    "/backups": DatabaseBackup,
    "/jobs": ListChecks,
    "/updates": ShieldAlert,
    "/infrastructure": Server,
};

/** Open a dashboard detail page from a summary, using the same visible action in each section.
 * @returns A keyboard-accessible navigation link.
 */
export function OverviewLink({
    to,
    children,
    hash,
    search,
    tone,
}: {
    readonly to: Priority["to"];
    readonly tone?: "danger" | "warning" | "unknown" | "clear";
    readonly hash?: string | undefined;
    readonly search?: Priority["search"];
    readonly children: ReactNode;
}) {
    const Icon = sections[hash ?? ""] ?? destinations[to];
    return (
        <Link
            to={to}
            {...(search && { search })}
            hashScrollIntoView={false}
            {...(hash ? { hash } : {})}
            data-tone={tone}
            className={
                tone
                    ? "priority-action"
                    : "arrow-link text-workspace-accent inline-block min-h-11 max-w-full rounded py-3 text-sm font-medium text-pretty wrap-anywhere hover:text-link-hover"
            }
        >
            {tone ? (
                <>
                    <Icon size={16} aria-hidden="true" />
                    <span>{children}</span>
                </>
            ) : (
                children
            )}
            <OpenArrow />
        </Link>
    );
}
