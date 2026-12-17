import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { DetailSection, Notice, OpenArrow, queryRefresh, Timestamp } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Boxes, ChevronDown, GitFork, Server } from "lucide-react";

import { api } from "../../api/client";
import { RelatedLink } from "../../layout/RelatedLink";
import { ResourceStatus } from "../infrastructure/ResourceStatus";
import { inventorySearch } from "../operations/inventoryLocation";
import { resourceLabel } from "../operations/resourceLabel";

const groups = {
    guest: "Guest systems",
    hosted: "Hosted applications",
    dependent: "Potentially affected",
    provider: "Depends on",
    peer: "Redundancy",
} as const;

type Impact = ToolContracts["ops_infrastructure_impact"];
const unknown =
    "Service users and interruption time are unknown. Other dependencies may exist.";

/** Follow known connections from an inventory panel, or inspect a versioned restart without leaving confirmation.
 * @param props - Current resource identity, optional section target and local interaction scope.
 * @returns Measured activity and grouped relationships, with explicit limits on what can be inferred.
 */
export function ResourceImpact({
    target,
    anchor,
    readOnly = false,
}: {
    readonly target: Omit<Impact["input"], "resultPage">;
    readonly anchor?: string;
    readonly readOnly?: boolean;
}) {
    const query = useQuery({
        queryKey: ["operations", "infrastructure", "impact", target],
        queryFn: ({ signal }) => api.maintenance.impact.query(target, { signal }),
        ...queryRefresh("normal"),
        retry: false,
    });
    const data = query.isError ? undefined : query.data;
    const applications = data?.links.filter(
        (row) =>
            row.project && (row.relation === "hosted" || row.relation === "dependent")
    ).length;
    const facts = [
        ["Applications in scope", applications || null],
        ["Dashboard accounts seen · 1 min", data?.dashboardClients],
        ["Your running agent tasks", data?.ownerRuns],
        ["Active jobs with a host lock", data?.hostJobs],
    ] as const;
    return (
        <DetailSection
            title={target.kind === "restart" ? "Restart impact" : "Dependencies"}
            icon={GitFork}
            anchor={anchor}
            framed={target.kind !== "restart"}
        >
            {query.isError && (
                <Notice tone="warning">
                    Impact unavailable. Check current service use before restarting.
                </Notice>
            )}
            {data && (
                <div className="space-y-3 text-sm wrap-anywhere">
                    <dl className="space-y-1.5 empty:hidden">
                        {facts.map(
                            ([name, value]) =>
                                value !== undefined &&
                                value !== null && (
                                    <div
                                        key={name}
                                        className="flex items-baseline justify-between gap-3"
                                    >
                                        <dt className="text-primary-300">{name}</dt>
                                        <dd className="font-medium text-primary-100 tabular-nums">
                                            {value}
                                        </dd>
                                    </div>
                                )
                        )}
                    </dl>
                    {Object.entries(groups).map(([key, label]) => {
                        const rows = data.links.filter((link) => link.relation === key);
                        if (rows.length === 0) return null;
                        return (
                            <details
                                key={key}
                                open={rows.length <= 4}
                                className="group/links overflow-clip rounded-lg border border-primary-700"
                            >
                                <summary className="flex min-h-10 cursor-pointer list-none items-center gap-2 px-3 py-2 font-medium text-primary-100 transition-colors hover:bg-primary-800 focus-visible:outline-offset-[-3px]">
                                    {label}
                                    <span className="text-xs text-primary-400 tabular-nums">
                                        {rows.length}
                                    </span>
                                    <ChevronDown
                                        size={15}
                                        aria-hidden="true"
                                        className="ml-auto shrink-0 text-primary-400 transition-transform group-open/links:rotate-180"
                                    />
                                </summary>
                                <ul className="divide-y divide-primary-800 border-t border-primary-700">
                                    {rows.map((link) => {
                                        const section = link.project
                                            ? "applications"
                                            : "hosts";
                                        const Icon = link.project ? Boxes : Server;
                                        const description = [
                                            link.project && resourceLabel(link.host),
                                            link.basis,
                                        ]
                                            .filter(Boolean)
                                            .join(" · ");
                                        const body = (
                                            <>
                                                <Icon
                                                    size={16}
                                                    className="shrink-0 text-primary-400"
                                                    aria-hidden="true"
                                                />
                                                <span className="min-w-0 flex-1">
                                                    <span className="block text-primary-100">
                                                        {resourceLabel(link.name)}
                                                    </span>
                                                    <span className="block text-xs text-primary-400">
                                                        {description}
                                                    </span>
                                                </span>
                                                <ResourceStatus
                                                    marker
                                                    state={
                                                        link.state === "healthy" ||
                                                        link.state === "stopped" ||
                                                        link.state === "unhealthy"
                                                            ? link.state
                                                            : "unknown"
                                                    }
                                                />
                                            </>
                                        );
                                        return (
                                            <li key={link.id}>
                                                {readOnly ? (
                                                    <div className="flex items-center gap-2.5 px-3 py-2">
                                                        {body}
                                                    </div>
                                                ) : (
                                                    <RelatedLink
                                                        detail={{
                                                            kind: "inventory",
                                                            section,
                                                            search: inventorySearch(
                                                                section,
                                                                link.id
                                                            ),
                                                        }}
                                                        className="flex items-center gap-2.5 px-3 py-2 text-primary-400 transition-colors hover:bg-primary-800 hover:text-primary-100 focus-visible:outline-offset-[-3px]"
                                                    >
                                                        {body}
                                                        <OpenArrow />
                                                    </RelatedLink>
                                                )}
                                            </li>
                                        );
                                    })}
                                </ul>
                            </details>
                        );
                    })}
                    {data.notes.map((note) => (
                        <p key={note} className="text-primary-300">
                            {note}
                        </p>
                    ))}
                    <p className="text-xs leading-relaxed text-primary-400">
                        {unknown} Inventory <Timestamp value={data.capturedAt} />
                    </p>
                </div>
            )}
            {!query.isError && !data && (
                <output className="text-sm text-primary-400">
                    Checking dependencies…
                </output>
            )}
        </DetailSection>
    );
}
