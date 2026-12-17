import { Badge, Button, Timestamp } from "@homelab/ui";
import { Archive, ChevronDown, ListChecks, Server } from "lucide-react";

import { resourceLabel } from "../operations/resourceLabel";
import { type Readiness, recoveryPriority } from "./recovery";

function presence(value: boolean | undefined | null) {
    if (value === true) return <Badge tone="positive">Present</Badge>;
    return value === false ? <Badge tone="warning">Check needed</Badge> : "Unknown";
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
        ],
        ["Configuration", alignment[inputs?.alignment ?? "unknown"]],
        ["External inputs", presence(inputs?.external)],
        ["Secret files", presence(inputs?.runtime)],
        ["Restore exercise", exercise?.date ?? "No record"],
        ["Replacement host", row.replacementTestedAt ?? "No record"],
    ] as const;
    return (
        <details className="group/recovery min-w-0 self-start overflow-clip rounded-xl border border-primary-700 bg-surface-card text-sm wrap-anywhere">
            <summary className="flex min-h-12 cursor-pointer list-none items-center gap-2.5 p-3 transition-colors hover:bg-primary-800 focus-visible:outline-offset-[-3px]">
                <Icon
                    aria-hidden="true"
                    size={17}
                    className="shrink-0 text-primary-400"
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
                <Badge className="max-w-[44%]" tone={priority.tone}>
                    {priority.label}
                </Badge>
                <ChevronDown
                    aria-hidden="true"
                    size={15}
                    className="shrink-0 text-primary-400 transition-transform group-open/recovery:rotate-180"
                />
            </summary>
            <div className="space-y-3 border-t border-primary-700 p-3">
                <dl className="grid gap-2">
                    {facts.map(([label, value]) => (
                        <div
                            key={label}
                            className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1"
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
                {exercise && (
                    <div className="space-y-1 border-t border-primary-700 pt-3">
                        <h4 className="font-medium text-primary-100">What was tested</h4>
                        <p className="leading-relaxed text-primary-300">
                            {exercise.scope}
                        </p>
                    </div>
                )}
                <div className="space-y-1 border-t border-primary-700 pt-3">
                    <h4 className="font-medium text-primary-100">Before reconnecting</h4>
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
                        className="w-full"
                        onClick={onOpen}
                    >
                        Inspect backup
                    </Button>
                )}
            </div>
        </details>
    );
}
