import {
    Button,
    DetailFacts,
    DetailSection,
    EmptyState,
    formatMetric,
    Inspector,
    QueryStatus,
    Timestamp,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Archive, Clock3, DatabaseBackup } from "lucide-react";
import { useState } from "react";

import { resourceLabel } from "../operations/resourceLabel";
import { AskMira } from "../operator/AskMira";
import { BackupActionDialog } from "./BackupActionDialog";
import { BackupStatus } from "./BackupStatus";
import type { BackupTarget } from "./backupTargets";
import { recoveryQuery } from "./recovery";
import { RecoveryItem } from "./RecoveryItem";
import { SnapshotDetails } from "./SnapshotDetails";
import type { BackupsSource } from "./useBackups";

/** Inspect both sources in one panel, including tasks that do not produce a PBS snapshot.
 * @param props - Selected record, independent read outcomes and return action.
 * @returns The latest job times and the selected group's paged history when available.
 */
export function BackupDetails({
    source,
    row,
    triggerId,
    onClose,
}: {
    readonly source: BackupsSource;
    readonly row: BackupTarget | undefined;
    readonly triggerId?: string | undefined;
    readonly onClose: () => void;
}) {
    const { jobs, catalog } = source;
    const task = row?.task;
    const group = row?.group;
    const taskId = group?.summary?.taskId ?? task?.id;
    const recovery = useQuery({ ...recoveryQuery, enabled: Boolean(taskId) });
    const record =
        !recovery.isError &&
        recovery.data?.find(
            (item) => item.taskId === taskId && (!group || group.id === item.groupId)
        );
    const [creating, setCreating] = useState<{ id: string; at: string }>();
    const ready = Boolean(
        group?.controls?.backup &&
        !group.controls.busy &&
        !catalog.stale &&
        row?.state !== "running"
    );
    const start = group?.controls?.backup && (
        <Button
            icon={DatabaseBackup}
            size="sm"
            variant="secondary"
            disabled={!ready}
            title="Back up now"
            className="ms-auto @max-[18rem]/backup-detail:px-2 @max-[17rem]/backup-detail:size-11 @max-[17rem]/backup-detail:p-0"
            onClick={() => setCreating({ id: group.id, at: group.latestAt })}
        >
            <span className="@max-[17rem]/backup-detail:sr-only">Back up now</span>
        </Button>
    );
    return (
        <Inspector
            navigation={
                row && (
                    <AskMira
                        subject={{
                            kind: "backup",
                            id: group?.id ?? task?.id,
                            name: row.title,
                            host: task?.host,
                            at: group?.latestAt ?? task?.lastSuccessAt,
                            status: row.state,
                        }}
                    />
                )
            }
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
            triggerId={triggerId}
        >
            <div className="@container/backup-detail space-y-4">
                <QueryStatus
                    query={jobs.query}
                    label="Loading backup status…"
                    source="Backup tasks"
                />
                {task && (
                    <DetailSection
                        icon={Clock3}
                        title="Task"
                        framed={false}
                        actions={
                            <div className="flex flex-1 items-center justify-between gap-2">
                                {row.state && <BackupStatus state={row.state} />}
                                {start}
                            </div>
                        }
                    >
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
                {!task && start}
                {record && <RecoveryItem row={record} embedded />}
                {creating && group && creating.id === group.id && (
                    <BackupActionDialog
                        title={row.title}
                        group={group}
                        review={{ operation: "backup", createdAt: creating.at }}
                        current={ready && creating.at === group.latestAt}
                        onClose={() => setCreating(undefined)}
                    />
                )}
                {group && (
                    <SnapshotDetails
                        key={group.id}
                        group={group}
                        title={row.title}
                        stale={catalog.stale}
                    />
                )}
                {!row && jobs.query.isSuccess && catalog.query.isSuccess && (
                    <EmptyState message="This backup target is no longer in the inventory." />
                )}
            </div>
        </Inspector>
    );
}
