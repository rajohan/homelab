import { ErrorNotice, FeedRow, SectionPanel, Timestamp } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import { Archive, Download, ListChecks, PackageSearch, Radio } from "lucide-react";
import type { ReactNode } from "react";

import type { OverviewReadings } from "./useOverviewReadings";

const colors = {
    neutral: "text-primary-200",
    healthy: "text-emerald-300",
    warning: "text-amber-300",
    info: "text-accent-300",
};

type Reading = {
    value: string;
    detail: ReactNode;
    time?: string | undefined;
    tone: keyof typeof colors;
};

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
        detail: [
            ...status.slice(1),
            latest ? "Last success" : "No successful backup reported",
        ]
            .filter(Boolean)
            .join(" · "),
        time: latest,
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
    return {
        value: `${r.available} available`,
        detail: [
            r.security ? `${r.security} security` : "No security updates reported",
            r.unknown > 0 && `${r.unknown} not checked`,
            missing > 0 && coverage,
        ]
            .filter(Boolean)
            .join(" · "),
        tone: r.available || r.security || r.incompleteSources ? "warning" : "healthy",
    };
}

function dependencyReading({ dependencies }: OverviewReadings): Reading {
    const { summary, fresh, snapshot, items, unknown, available } = dependencies;
    let detail = "No dependency data";
    if (fresh) {
        detail = [
            `${items.length - unknown} checked`,
            unknown > 0 && `${unknown} unavailable`,
        ]
            .filter(Boolean)
            .join(" · ");
    } else if (snapshot) {
        detail = "Last check";
    } else if (items.length > 0) {
        detail = `${items.length} tracked`;
    }
    return {
        value: available.length > 0 ? `${available.length} available` : summary,
        detail,
        time: fresh ? undefined : snapshot?.capturedAt,
        tone: !fresh || unknown || available.length > 0 ? "warning" : "healthy",
    };
}

function jobReading(r: OverviewReadings): Reading {
    if (!r.queue)
        return { value: "Unavailable", detail: "No current queue data", tone: "neutral" };
    const queued = r.jobCount("queued"),
        running = r.jobCount("running");
    const failures = r.queue.failuresLastDay;
    const online = r.queue.workers.filter((worker) => worker.online).length;
    const offline = online === 0;
    const workerState = offline ? "Offline" : undefined;
    const condition = r.queue.control.paused ? "Paused" : workerState;
    const waiting = queued ? `${queued} queued` : "Idle";
    const activity = running ? `${running} running` : waiting;
    const activityTone = queued || running ? "info" : "neutral";
    const counts = [
        condition && running > 0 && `${running} running`,
        (condition || running) && queued > 0 && `${queued} queued`,
    ]
        .filter(Boolean)
        .join(" · ");
    return {
        value: condition ?? activity,
        detail:
            failures > 0 ? (
                <>
                    {counts && `${counts} · `}
                    <span className={colors.warning}>{failures}</span>&nbsp;failed or
                    timed out in&nbsp;24h
                </>
            ) : (
                counts || `${online} ${online === 1 ? "worker" : "workers"} online`
            ),
        tone: condition ? "warning" : activityTone,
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
            hash: "incidents",
            icon: Radio,
            reading: incidentReading(r),
            query: r.incidents,
        },
        {
            label: "Backups",
            to: "/backups",
            hash: "protection",
            icon: Archive,
            reading: backupReading(r),
            query: r.protection.query,
        },
        {
            label: "Software updates",
            to: "/updates",
            hash: "software",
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
            hash: "workers",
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
            <ul className="overview-operations flex flex-1 flex-col divide-y divide-primary-700">
                {items.map((item) => {
                    const { label, to, icon: Icon, reading, query } = item;
                    return (
                        <li key={label} className="flex flex-1 flex-col">
                            <FeedRow
                                render={(props) => (
                                    <Link
                                        {...props}
                                        to={to}
                                        hash={item.hash}
                                        hashScrollIntoView={false}
                                        {...("reviewFailures" in item &&
                                            item.reviewFailures && {
                                                hash: "history",
                                                search: {
                                                    history: "failures24h" as const,
                                                },
                                            })}
                                    />
                                )}
                                icon={
                                    <Icon className="text-primary-400 group-hover:text-accent-300" />
                                }
                                status={
                                    <span
                                        className={`font-semibold tabular-nums ${query.isPending ? colors.neutral : colors[reading.tone]}`}
                                    >
                                        {query.isPending ? "Checking…" : reading.value}
                                    </span>
                                }
                                detail={
                                    !query.isPending &&
                                    reading.detail && (
                                        <span className="text-xs leading-5 text-pretty text-primary-400">
                                            {reading.detail}
                                            {reading.time && (
                                                <>
                                                    {" "}
                                                    <Timestamp value={reading.time} />
                                                </>
                                            )}
                                        </span>
                                    )
                                }
                            >
                                <strong className="font-semibold text-primary-50">
                                    {label}
                                </strong>
                            </FeedRow>
                            {query.error && (
                                <div className="px-4 pb-3 sm:px-5">
                                    <ErrorNotice error={query.error} />
                                </div>
                            )}
                        </li>
                    );
                })}
            </ul>
        </SectionPanel>
    );
}
