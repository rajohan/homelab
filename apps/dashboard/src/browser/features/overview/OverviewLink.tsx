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

import { useDetailLink } from "../../layout/detailLink";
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
    const detailLink = useDetailLink();
    function destination() {
        if (search && "incident" in search)
            return detailLink({ kind: "incident", id: search.incident });
        if (search && "backup" in search)
            return detailLink({ kind: "backup", id: search.backup });
        if (
            search &&
            (hash === "hosts" || hash === "services" || hash === "applications")
        )
            return detailLink({ kind: "inventory", section: hash, search });
        return {
            to,
            hashScrollIntoView: false,
            ...(hash ? { hash } : {}),
            ...(search && { search }),
        };
    }
    const Icon = sections[hash ?? ""] ?? destinations[to];
    return (
        <Link
            {...destination()}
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
