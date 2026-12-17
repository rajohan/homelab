import { Badge, Button, formatDateTimeParts, Timestamp } from "@homelab/ui";
import { Archive, ChevronDown, ListChecks, Server } from "lucide-react";

import { resourceLabel } from "../operations/resourceLabel";
import { type Readiness, recoveryPriority } from "./recovery";

function presence(value: boolean | undefined | null) {
    if (value === true) return <Badge tone="positive">Present</Badge>;
    return value === false ? <Badge tone="warning">Check needed</Badge> : "Unknown";
}

// A recorded exercise is a calendar day, independent of the viewer's time zone.
function drillDate(day?: string | null) {
    return day ? formatDateTimeParts(day + "T12:00:00")[0] : "No record";
}

const alignment = {
    current: "In sync",
    drift: "Drift detected",
    restart: "Restart pending",
    unknown: "Unknown",
};

/** Separate the current copy and configuration from dated, bounded restoration evidence.
 * @param props - One known PBS group and optional link to its exact inventory record.
 * @returns A disclosure usable in both the fleet list and the backup inspector. */
export function RecoveryItem({
    row,
    embedded = false,
    onOpen,
}: {
    readonly row: Readiness;
    readonly embedded?: boolean;
    readonly onOpen?: (() => void) | undefined;
}) {
    const priority = recoveryPriority(row);
    const { exercise, inputs } = row;
    const Icon = embedded ? ListChecks : Server;
    const facts = [
        [
            "Latest snapshot",
            row.latestAt ? <Timestamp key="latest" value={row.latestAt} /> : "Unknown",
            "@min-[36rem]/recovery:hidden",
        ],
        ["Backup task", resourceLabel(row.backup ?? "unknown")],
        [
            "Latest verification",
            row.verification === "verified" ? (
                <Badge key="verified" tone="positive">
                    Verified
                </Badge>
            ) : (
                resourceLabel(row.verification ?? "unknown")
            ),
            "@min-[47rem]/recovery:hidden",
        ],
        ["Configuration", alignment[inputs?.alignment ?? "unknown"]],
        ["External inputs", presence(inputs?.external)],
        ["Secret files", presence(inputs?.runtime)],
        ["Restore exercise", drillDate(exercise?.date), "@min-[57rem]/recovery:hidden"],
        ["Replacement host", drillDate(row.replacementTestedAt)],
    ] as const;
    return (
        <details className="group/recovery @container/recovery min-w-0 self-start overflow-clip rounded-xl border border-primary-700 bg-surface-card text-sm wrap-anywhere">
            <summary className="flex min-h-12 cursor-pointer list-none items-center gap-2.5 p-3 transition-colors hover:bg-primary-800 focus-visible:outline-offset-[-3px] @max-[16rem]/recovery:grid @max-[16rem]/recovery:grid-cols-[auto_minmax(0,1fr)_auto] @max-[16rem]/recovery:items-start @max-[16rem]/recovery:gap-y-1.5">
                <Icon
                    aria-hidden="true"
                    size={17}
                    className="shrink-0 text-primary-400 @max-[16rem]/recovery:mt-0.5"
                />
                <span className="min-w-0 flex-1">
                    <span className="block font-medium text-primary-100">
                        {embedded ? "Recovery" : resourceLabel(row.host ?? row.group)}
                    </span>
                    {!embedded && row.host && (
                        <span className="block text-xs text-primary-400">
                            {row.group}
                        </span>
                    )}
                </span>
                {!embedded && (
                    <>
                        <span className="hidden w-48 text-xs text-primary-400 @min-[36rem]/recovery:grid @min-[36rem]/recovery:gap-0.5">
                            Latest snapshot
                            <span className="text-primary-200">
                                {row.latestAt ? (
                                    <Timestamp value={row.latestAt} />
                                ) : (
                                    "Unknown"
                                )}
                            </span>
                        </span>
                        <span className="hidden w-36 text-xs text-primary-400 @min-[47rem]/recovery:grid @min-[47rem]/recovery:gap-0.5">
                            Verification
                            <span className="text-primary-200">
                                {resourceLabel(row.verification ?? "unknown")}
                            </span>
                        </span>
                        <span className="hidden w-36 text-xs text-primary-400 @min-[57rem]/recovery:grid @min-[57rem]/recovery:gap-0.5">
                            Restore exercise
                            <span className="text-primary-200 tabular-nums">
                                {drillDate(exercise?.date)}
                            </span>
                        </span>
                    </>
                )}
                <span className="flex max-w-[45%] justify-end @max-[16rem]/recovery:col-start-2 @max-[16rem]/recovery:row-start-2 @max-[16rem]/recovery:max-w-full @max-[16rem]/recovery:justify-start @min-[36rem]/recovery:w-36">
                    <Badge tone={priority.tone}>{priority.label}</Badge>
                </span>
                <ChevronDown
                    aria-hidden="true"
                    size={15}
                    className="shrink-0 text-primary-400 transition-transform group-open/recovery:rotate-180 @max-[16rem]/recovery:mt-0.5"
                />
            </summary>
            <div className="grid min-w-0 gap-3 border-t border-primary-700 p-3 @min-[46rem]/recovery:grid-cols-2 @min-[46rem]/recovery:gap-x-8 @min-[46rem]/recovery:p-4">
                <div className="min-w-0 space-y-3">
                    <dl className="grid gap-2">
                        {facts.map(([label, value, inSummary]) => (
                            <div
                                key={label}
                                className={`flex flex-wrap items-center justify-between gap-x-3 gap-y-1 ${embedded ? "" : (inSummary ?? "")}`}
                            >
                                <dt className="text-primary-400">{label}</dt>
                                <dd className="min-w-0 text-primary-100">{value}</dd>
                            </div>
                        ))}
                    </dl>
                    {inputs && (
                        <p className="text-xs leading-relaxed text-primary-400">
                            Files checked <Timestamp value={inputs.checkedAt} />. Presence
                            does not confirm usable credentials.
                        </p>
                    )}
                </div>
                <div className="min-w-0 space-y-3 border-t border-primary-700 pt-3 @min-[46rem]/recovery:border-t-0 @min-[46rem]/recovery:pt-0">
                    {exercise && (
                        <div className="space-y-1">
                            <h4 className="font-medium text-primary-100">
                                What was tested
                            </h4>
                            <p className="leading-relaxed text-primary-300">
                                {exercise.scope}
                            </p>
                        </div>
                    )}
                    <div className="space-y-1 not-first:border-t not-first:border-primary-700 not-first:pt-3">
                        <h4 className="font-medium text-primary-100">
                            Before reconnecting
                        </h4>
                        <p className="leading-relaxed text-primary-300">
                            {row.instructions ??
                                "Match this group to one current guest before using host-specific recovery instructions."}
                        </p>
                    </div>
                    {onOpen && (
                        <Button
                            id={"recovery-target-" + row.taskId}
                            icon={Archive}
                            size="sm"
                            variant="secondary"
                            className="w-full @min-[32rem]/recovery:ms-auto @min-[32rem]/recovery:flex @min-[32rem]/recovery:w-fit"
                            onClick={onOpen}
                        >
                            Inspect backup
                        </Button>
                    )}
                </div>
            </div>
        </details>
    );
}
