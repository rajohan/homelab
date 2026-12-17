import { BreakableName, Card, Timestamp } from "@homelab/ui";
import { CircleCheck, CircleHelp, PackageOpen, TriangleAlert } from "lucide-react";

import { FleetCoverage } from "./FleetCoverage";
import { OverviewLink } from "./OverviewLink";
import { overviewPriorities } from "./overviewPriority";
import type { OverviewReadings } from "./useOverviewReadings";

/** Show the most urgent observation and every other affected domain, with routine maintenance alongside.
 * @returns Current homelab health and links to the source of each reading.
 */
export function PrioritySummary({ readings }: { readonly readings: OverviewReadings }) {
    const [priority, ...others] = overviewPriorities(readings);
    if (!priority) return null;
    const appearance = {
        clear: {
            icon: CircleCheck,
            color: "text-emerald-300",
        },
        danger: {
            icon: TriangleAlert,
            color: "text-red-300",
        },
        warning: {
            icon: TriangleAlert,
            color: "text-amber-300",
        },
        unknown: {
            icon: CircleHelp,
            color: "text-primary-300",
        },
    }[priority.tone];
    const Icon = appearance.icon;
    return (
        <Card
            aria-label="Operational priority"
            data-priority={priority.tone}
            className="grid min-w-0 items-center gap-x-8 gap-y-4 p-4 sm:px-7 sm:py-6 @min-[47rem]/overview:grid-cols-[minmax(0,1fr)_minmax(20rem,42%)]"
        >
            <div className="priority-lead min-w-0">
                <div className="flex items-start gap-3">
                    <Icon
                        size={22}
                        aria-hidden="true"
                        className={`mt-1 shrink-0 sm:mt-2 ${appearance.color}`}
                    />
                    <div className="min-w-0">
                        <h2 className="text-2xl leading-tight font-semibold tracking-[-0.04em] text-balance wrap-anywhere sm:text-3xl">
                            <BreakableName>{priority.title}</BreakableName>
                        </h2>
                        <p className="mt-1.5 max-w-prose text-sm leading-relaxed wrap-anywhere text-primary-300">
                            {priority.detail}
                            {priority.time && (
                                <>
                                    {" "}
                                    <Timestamp value={priority.time} />
                                </>
                            )}
                        </p>
                        {priority.tone !== "clear" && (
                            <OverviewLink
                                to={priority.to}
                                hash={priority.hash}
                                search={priority.search}
                            >
                                {priority.action}
                            </OverviewLink>
                        )}
                        {priority.tone === "clear" &&
                            (readings.available > 0 ||
                                readings.dependencies.available.length > 0) && (
                                <div className="mt-1 flex flex-wrap items-center gap-x-3 text-accent-300">
                                    <PackageOpen size={15} aria-hidden="true" />
                                    {readings.available > 0 && (
                                        <OverviewLink to="/updates" hash="software">
                                            {readings.available} software{" "}
                                            {readings.available === 1
                                                ? "update"
                                                : "updates"}
                                        </OverviewLink>
                                    )}
                                    {readings.dependencies.available.length > 0 && (
                                        <OverviewLink to="/updates" hash="dependencies">
                                            {readings.dependencies.available.length}{" "}
                                            {readings.dependencies.available.length === 1
                                                ? "dependency update"
                                                : "dependency updates"}
                                        </OverviewLink>
                                    )}
                                </div>
                            )}
                    </div>
                </div>
            </div>
            <FleetCoverage readings={readings} />
            {others.length > 0 && (
                <ul
                    aria-label="Also needs attention"
                    className="priority-actions @min-[47rem]/overview:col-span-2"
                >
                    {others.map((item) => (
                        <li key={JSON.stringify([item.to, item.hash, item.title])}>
                            <OverviewLink
                                to={item.to}
                                hash={item.hash}
                                search={item.search}
                                tone={item.tone}
                            >
                                {item.title}
                            </OverviewLink>
                        </li>
                    ))}
                </ul>
            )}
        </Card>
    );
}
