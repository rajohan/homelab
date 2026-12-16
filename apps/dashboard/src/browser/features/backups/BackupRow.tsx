import { formatMetric, OpenArrow, Timestamp } from "@homelab/ui";
import { LockKeyhole } from "lucide-react";

import { BackupStatus } from "./BackupStatus";
import type { BackupTarget } from "./backupTargets";

const barColors = {
    verified: "bg-emerald-300/75",
    unverified: "bg-amber-300",
    failed: "bg-rose-400",
};

/** Keep the task badge independent of the verification breakdown for this target.
 * @param props - One target and the inspector selection action.
 * @returns A single focusable row with a proportional breakdown of retained copies.
 */
export function BackupRow({
    row,
    onSelect,
}: {
    readonly row: BackupTarget;
    readonly onSelect: (row: BackupTarget) => void;
}) {
    const { icon: Icon, title, detail, group, summary, state, task } = row;
    const time = group?.latestAt ?? task?.lastSuccessAt;
    const total = group?.snapshotCount ?? 0;
    return (
        <button
            type="button"
            id={"backup-target-" + row.key}
            className="backup-target group"
            onClick={() => onSelect(row)}
        >
            <Icon className="backup-icon text-accent-300" size={18} aria-hidden="true" />
            <span className="backup-name">
                <span className="line-clamp-2 font-medium wrap-anywhere">{title}</span>
                <span className="block truncate text-xs text-primary-400" title={detail}>
                    {detail}
                </span>
            </span>
            <span className="backup-last">
                <span className="text-primary-400">
                    {group ? "Latest snapshot" : "Last success"}
                    {summary && group?.summary?.latestVerification === "failed" && (
                        <span className="ms-1 text-rose-400">· Failed verification</span>
                    )}
                </span>
                {time ? <Timestamp value={time} /> : <span>Not reported</span>}
            </span>
            {group && (
                <span className="backup-copies">
                    <span className="flex flex-wrap items-center justify-between gap-x-2 text-primary-300">
                        <span>
                            {total} {total === 1 ? "snapshot" : "snapshots"}
                        </span>
                        {summary && summary.protected > 0 && (
                            <span
                                className="inline-flex items-center gap-1 text-accent-300"
                                title="Protected"
                            >
                                <LockKeyhole size={12} aria-hidden="true" />
                                {summary.protected}
                                <span className="sr-only"> protected</span>
                            </span>
                        )}
                        <span title="Latest logical size before deduplication">
                            <span className="sr-only">Latest logical size </span>
                            {formatMetric(group.latestSizeBytes, "bytes")}
                        </span>
                    </span>
                    <span aria-hidden="true" className="backup-track">
                        {summary &&
                            (["verified", "unverified", "failed"] as const).map(
                                (key) =>
                                    summary[key] > 0 && (
                                        <span
                                            key={key}
                                            style={{ flexGrow: summary[key] }}
                                            className={
                                                "min-w-1 rounded-full " + barColors[key]
                                            }
                                        />
                                    )
                            )}
                    </span>
                    {summary ? (
                        <span className="flex flex-wrap gap-x-2 text-primary-400">
                            <span>{summary.verified} verified</span>
                            {summary.unverified > 0 && (
                                <span className="text-amber-300">
                                    {summary.unverified} unverified
                                </span>
                            )}
                            {summary.failed > 0 && (
                                <span className="text-rose-400">
                                    {summary.failed} failed
                                </span>
                            )}
                        </span>
                    ) : (
                        <span className="text-primary-400">Verification unknown</span>
                    )}
                </span>
            )}
            <span className="backup-status">
                {state && <span className="sr-only">Task </span>}
                {state ? (
                    <BackupStatus state={state} />
                ) : (
                    <span className="text-xs text-primary-400">No task</span>
                )}
            </span>
            <OpenArrow className="backup-arrow text-primary-400 group-hover:text-accent-300 group-focus-visible:text-accent-300" />
        </button>
    );
}
