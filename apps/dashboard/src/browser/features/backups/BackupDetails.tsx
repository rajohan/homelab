import {
    DetailFacts,
    DetailSection,
    EmptyState,
    formatMetric,
    Inspector,
    QueryStatus,
    Timestamp,
} from "@homelab/ui";
import { Archive, Clock3 } from "lucide-react";

import { resourceLabel } from "../operations/resourceLabel";
import { BackupStatus } from "./BackupStatus";
import type { BackupTarget } from "./backupTargets";
import { SnapshotDetails } from "./SnapshotDetails";
import type { BackupsSource } from "./useBackups";

/** Inspect both sources in one panel, including tasks that do not produce a PBS snapshot.
 * @param props - Selected record, independent read outcomes and return action.
 * @returns The latest job times and the selected group's paged history when available.
 */
export function BackupDetails({
    source,
    row,
    onClose,
}: {
    readonly source: BackupsSource;
    readonly row: BackupTarget | undefined;
    readonly onClose: () => void;
}) {
    const { jobs, catalog } = source;
    const task = row?.task;
    const group = row?.group;
    return (
        <Inspector
            title={row?.title ?? "Backup details"}
            icon={row?.icon ?? Archive}
            compactTitle="Backup"
            onClose={onClose}
            description={
                group
                    ? [group.datastore, group.namespace, group.name]
                          .filter(Boolean)
                          .join(" / ")
                    : row?.detail
            }
            titleAccessory={row?.state && <BackupStatus state={row.state} />}
            triggerId={row && "backup-target-" + row.key}
        >
            <div className="space-y-4">
                <QueryStatus
                    query={jobs.query}
                    label="Loading backup status…"
                    source="Backup tasks"
                />
                {task && (
                    <DetailSection icon={Clock3} title="Task" framed={false}>
                        <DetailFacts
                            layout="row"
                            items={[
                                {
                                    label: "Source",
                                    value: resourceLabel(task.host) + " · " + task.task,
                                },
                                {
                                    label: "Last success",
                                    value: task.lastSuccessAt ? (
                                        <Timestamp value={task.lastSuccessAt} />
                                    ) : (
                                        "Not reported"
                                    ),
                                },
                                {
                                    label: "Last failure",
                                    value: task.lastFailureAt ? (
                                        <Timestamp value={task.lastFailureAt} />
                                    ) : (
                                        "Not reported"
                                    ),
                                },
                                {
                                    label: "Maximum age",
                                    value: formatMetric(
                                        task.maximumAgeSeconds,
                                        "seconds"
                                    ),
                                },
                            ]}
                        />
                    </DetailSection>
                )}
                <QueryStatus
                    query={catalog.query}
                    label="Loading backup groups…"
                    source="Snapshot catalog"
                />
                {group && (
                    <SnapshotDetails key={group.id} group={group} stale={catalog.stale} />
                )}
                {!row && jobs.query.isSuccess && catalog.query.isSuccess && (
                    <EmptyState message="This backup target is no longer in the inventory." />
                )}
            </div>
        </Inspector>
    );
}
