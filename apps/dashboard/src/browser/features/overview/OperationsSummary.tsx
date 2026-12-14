import { ErrorNotice, formatDateTime, SectionPanel } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import {
    Archive,
    ChevronRight,
    Download,
    ListChecks,
    PackageSearch,
    Radio,
} from "lucide-react";

import type { OverviewReadings } from "./useOverviewReadings";

const colors = {
    neutral: "text-primary-200",
    healthy: "text-emerald-300",
    warning: "text-amber-300",
    info: "text-accent-300",
};

type Reading = { value: string; detail: string; tone: keyof typeof colors };

function incidentReading(r: OverviewReadings): Reading {
    if (!r.alerts)
        return {
            value: "Unavailable",
            detail: "No current monitoring data",
            tone: "neutral",
        };
    const count = (state: string) =>
        r.alerts?.counts.find((i) => i.state === state)?.count ?? 0;
    const suppressed = count("suppressed");
    const quietTone = suppressed ? "neutral" : "healthy";
    const quiet = suppressed ? `${suppressed} suppressed` : "All clear";
    return {
        value: r.active ? `${r.active} active` : quiet,
        detail: [
            r.active > 0 && suppressed > 0 && `${suppressed} suppressed`,
            `${count("resolved")} resolved`,
        ]
            .filter(Boolean)
            .join(" · "),
        tone: r.active ? "warning" : quietTone,
    };
}

function backupReading(r: OverviewReadings): Reading {
    const { rows, stale, counts, latest } = r.protection;
    if (stale || rows.length === 0)
        return {
            value: "Unavailable",
            detail: "No current backup tasks",
            tone: "neutral",
        };
    const { healthy, running, attention, unknown } = counts;
    const status = [
        attention > 0 && `${attention} ${attention === 1 ? "needs" : "need"} attention`,
        unknown > 0 && `${unknown} unknown`,
        running > 0 && `${running} running`,
        healthy > 0 && `${healthy} healthy`,
    ].filter((entry) => entry !== false);
    const normalTone = running ? "info" : "healthy";
    return {
        value: status[0] ?? "Unavailable",
        detail: [...status.slice(1), latest && `Last success ${formatDateTime(latest)}`]
            .filter(Boolean)
            .join(" · "),
        tone: attention || unknown ? "warning" : normalTone,
    };
}

function updateReading(r: OverviewReadings): Reading {
    const missing = r.missingSources;
    const coverage = `${missing} missing or stale ${missing === 1 ? "source" : "sources"}`;
    if (r.reports.length === 0)
        return {
            value: "Unavailable",
            detail: missing ? coverage : "No current update inventory",
            tone: "neutral",
        };
    const availabilityTone = r.available ? "info" : "healthy";
    return {
        value: `${r.available} available`,
        detail: [
            r.security ? `${r.security} security` : "No security updates reported",
            r.unknown > 0 && `${r.unknown} not checked`,
            missing > 0 && coverage,
        ]
            .filter(Boolean)
            .join(" · "),
        tone: r.security || r.incompleteSources ? "warning" : availabilityTone,
    };
}

function dependencyReading({ dependencies }: OverviewReadings): Reading {
    const { summary, fresh, unknown, available } = dependencies;
    const tone = available.length > 0 ? "info" : "healthy";
    return {
        value: available.length > 0 ? `${available.length} available` : summary,
        detail: unknown
            ? `${unknown} ${unknown === 1 ? "check" : "checks"} unavailable`
            : "",
        tone: !fresh || unknown ? "warning" : tone,
    };
}

function jobReading(r: OverviewReadings): Reading {
    if (!r.queue)
        return { value: "Unavailable", detail: "No current queue data", tone: "neutral" };
    const queued = r.jobCount("queued"),
        running = r.jobCount("running");
    const failures = r.queue.failuresLastDay;
    const offline = r.queue.workers.every((worker) => !worker.online);
    const workerState = offline ? "Offline" : undefined;
    const condition = r.queue.control.paused ? "Paused" : workerState;
    const waiting = queued ? `${queued} queued` : "Idle";
    const activity = running ? `${running} running` : waiting;
    const activityTone = queued || running ? "info" : "neutral";
    return {
        value: condition ?? activity,
        detail: [
            condition && running > 0 && `${running} running`,
            (condition || running) && queued > 0 && `${queued} queued`,
            failures > 0 && `${failures} failed or timed out · 24h`,
        ]
            .filter(Boolean)
            .join(" · "),
        tone: condition || failures ? "warning" : activityTone,
    };
}

/** Show the current state of each operational domain and link to its detailed readings.
 * @param props - Independently refreshed observations, including any source errors.
 * @returns Navigable summaries with secondary context from the same observations.
 */
export function OperationsSummary({
    readings: r,
}: {
    readonly readings: OverviewReadings;
}) {
    const items = [
        {
            label: "Incidents",
            to: "/alerts",
            icon: Radio,
            reading: incidentReading(r),
            query: r.incidents,
        },
        {
            label: "Backups",
            to: "/backups",
            icon: Archive,
            reading: backupReading(r),
            query: r.protection.query,
        },
        {
            label: "Software updates",
            to: "/updates",
            icon: Download,
            reading: updateReading(r),
            query: r.updates,
        },
        {
            label: "Source dependencies",
            to: "/updates",
            icon: PackageSearch,
            reading: dependencyReading(r),
            query: r.dependencies.query,
            hash: "dependencies",
        },
        {
            label: "Jobs",
            to: "/jobs",
            icon: ListChecks,
            reading: jobReading(r),
            query: r.worker,
            reviewFailures: Boolean(
                r.queue?.failuresLastDay &&
                !r.queue.control.paused &&
                r.queue.workers.some((worker) => worker.online) &&
                !r.jobCount("queued") &&
                !r.jobCount("running")
            ),
        },
    ] as const;
    return (
        <SectionPanel icon={ListChecks} title="Operations">
            <ul className="flex flex-1 flex-col divide-y divide-primary-700">
                {items.map((item) => {
                    const { label, to, icon: Icon, reading, query } = item;
                    return (
                        <li key={label} className="flex flex-1 flex-col">
                            <Link
                                to={to}
                                {...("hash" in item && { hash: item.hash })}
                                {...("reviewFailures" in item &&
                                    item.reviewFailures && {
                                        hash: "history",
                                        search: { history: "failures24h" as const },
                                    })}
                                className="group grid min-h-16 flex-1 grid-cols-[1.125rem_minmax(0,1fr)_auto] items-center gap-x-3 gap-y-1 rounded-md px-1 py-2.5 hover:bg-primary-800/70 focus-visible:outline-2 focus-visible:outline-accent-300"
                            >
                                <Icon
                                    size={17}
                                    className="text-primary-400 group-hover:text-accent-300"
                                    aria-hidden="true"
                                />
                                <div className="flex min-w-0 flex-wrap items-baseline justify-between gap-x-3 gap-y-1">
                                    <span className="text-sm font-semibold text-primary-50">
                                        {label}
                                    </span>
                                    <span
                                        className={`text-sm font-semibold tabular-nums ${query.isPending ? colors.neutral : colors[reading.tone]}`}
                                    >
                                        {query.isPending ? "Checking…" : reading.value}
                                    </span>
                                </div>
                                <ChevronRight
                                    size={14}
                                    className="text-primary-400 group-hover:text-accent-300"
                                    aria-hidden="true"
                                />
                                {!query.isPending && reading.detail && (
                                    <span className="col-start-2 col-end-4 text-xs leading-relaxed wrap-anywhere text-primary-400">
                                        {reading.detail}
                                    </span>
                                )}
                            </Link>
                            {query.error && <ErrorNotice error={query.error} />}
                        </li>
                    );
                })}
            </ul>
        </SectionPanel>
    );
}
