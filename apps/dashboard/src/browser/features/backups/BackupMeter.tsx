import { QueryStatus } from "@homelab/ui";
import { LockKeyhole } from "lucide-react";
import { useState } from "react";

import { ObservationBadge } from "../operations/ObservationBadge";
import type { BackupFilter } from "./backupTargets";
import type { BackupsSource } from "./useBackups";

const categories = {
    tasks: [
        ["healthy", "Healthy", "text-emerald-300"],
        ["running", "Running", "text-accent-300"],
        ["attention", "Attention", "text-amber-300"],
        ["unknown", "Unknown", "text-primary-400"],
    ],
    snapshots: [
        ["verified", "Verified", "text-emerald-300"],
        ["unverified", "Unverified", "text-amber-300"],
        ["failed", "Failed", "text-rose-400"],
        ["protected", "Protected", "text-accent-300"],
    ],
} as const;

/** Show one observation stream. Protected snapshots can have any verification state.
 * @param props - Source, stream and the single active inventory filter.
 * @returns A total and four keyboard-accessible filters with independent freshness.
 */
export function BackupMeter({
    source,
    kind,
    filter,
    onFilter,
}: {
    readonly source: BackupsSource;
    readonly kind: "tasks" | "snapshots";
    readonly filter: BackupFilter | undefined;
    readonly onFilter: (filter: BackupFilter) => void;
}) {
    const [pointed, setPointed] = useState<BackupFilter>();
    const tasks = kind === "tasks";
    const { jobs, catalog, totals, complete } = source;
    const { query, stale } = tasks ? jobs : catalog;
    const data = query.data;
    const total = tasks ? jobs.rows.length : totals.snapshots;
    const title = tasks ? "Tasks" : "Snapshots";
    const metrics = categories[kind].map(([key, label, color]) => {
        let count: number | undefined;
        if (
            key === "healthy" ||
            key === "attention" ||
            key === "running" ||
            key === "unknown"
        ) {
            if (data?.inventory && (!jobs.stale || key === "unknown"))
                count = jobs.counts[key];
        } else if (complete) count = totals[key];
        return { key, label, color, count };
    });
    const active = pointed ?? filter;
    const highlight = metrics.find(
        (m) => m.key === active && m.key !== "protected" && m.count
    );
    const current = !stale && (tasks || complete);
    const totalLabel = data?.inventory ? total : "—";
    return (
        <section
            aria-label={tasks ? "Backup task health" : "Snapshot verification"}
            id={tasks ? "protection" : "snapshots"}
            className="backup-observation"
        >
            <div className="backup-dial">
                <button
                    type="button"
                    className="backup-total"
                    title={
                        !tasks && data?.inventory
                            ? catalog.groups.length + " snapshot groups"
                            : undefined
                    }
                    aria-pressed={filter === kind}
                    aria-label={`Filter by all ${kind} (${totalLabel})`}
                    disabled={!total && filter !== kind}
                    onClick={() => onFilter(kind)}
                >
                    <svg
                        aria-hidden="true"
                        viewBox="0 0 100 100"
                        fill="none"
                        stroke="currentColor"
                        className="absolute inset-0 size-full"
                    >
                        <circle
                            cx="50"
                            cy="50"
                            r="48"
                            strokeWidth="2"
                            pathLength="100"
                            strokeDasharray="0.28 1.72"
                            className="text-primary-500/70"
                        />
                        <circle
                            cx="50"
                            cy="50"
                            r="42"
                            strokeWidth="5"
                            className="text-primary-700"
                        />
                        {current &&
                            total > 0 &&
                            metrics.map(({ key, color, count }, index) => {
                                if (!count || key === "protected") return null;
                                const portion = (100 * count) / total;
                                const before = metrics
                                    .slice(0, index)
                                    .reduce((sum, m) => sum + (m.count ?? 0), 0);
                                const gap =
                                    total === count ? 0 : Math.min(portion / 4, 0.95);
                                const light = key === highlight?.key;
                                return (
                                    <circle
                                        key={key}
                                        cx="50"
                                        cy="50"
                                        r="42"
                                        pathLength="100"
                                        strokeWidth={light ? 7 : 5}
                                        strokeDasharray={`${portion - gap} 100`}
                                        strokeDashoffset={
                                            (-100 * before) / total - gap / 2
                                        }
                                        transform="rotate(-90 50 50)"
                                        className={
                                            "backup-arc " +
                                            color +
                                            (highlight && !light ? " opacity-35" : "")
                                        }
                                    />
                                );
                            })}
                    </svg>
                    <span className="backup-count">{totalLabel}</span>
                    <span className="text-xs text-primary-300">{title}</span>
                </button>
                {data && stale && !query.isError && (
                    <ObservationBadge
                        configured={data.configured}
                        available={Boolean(data.inventory)}
                        stale
                    />
                )}
            </div>
            {data ? (
                <div className="backup-counters">
                    {metrics.map(({ key, label, color, count }) => (
                        <button
                            type="button"
                            key={key}
                            className="backup-counter"
                            aria-pressed={filter === key}
                            disabled={!count && filter !== key}
                            onClick={() => onFilter(key)}
                            onMouseEnter={() => setPointed(key)}
                            onMouseLeave={() => setPointed(undefined)}
                            onFocus={() => setPointed(key)}
                            onBlur={() => setPointed(undefined)}
                        >
                            {key === "protected" ? (
                                <LockKeyhole
                                    size={13}
                                    aria-hidden="true"
                                    className={count ? color : "text-primary-500"}
                                />
                            ) : (
                                <span
                                    aria-hidden="true"
                                    className={
                                        "size-2 rounded-full bg-current " +
                                        (count ? color : "text-primary-500")
                                    }
                                />
                            )}
                            <span>{label}</span>
                            <span
                                className={
                                    "font-semibold tabular-nums " +
                                    (count ? color : "text-primary-400")
                                }
                            >
                                {count ?? "—"}
                            </span>
                        </button>
                    ))}
                </div>
            ) : (
                <QueryStatus query={query} label={`Loading ${kind}…`} source={title} />
            )}
            {data && query.isError && (
                <div className="col-span-full">
                    <QueryStatus
                        query={query}
                        label={`Loading ${kind}…`}
                        source={title}
                    />
                </div>
            )}
        </section>
    );
}
