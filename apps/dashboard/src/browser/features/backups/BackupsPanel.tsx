import {
    Button,
    EmptyState,
    ScrollList,
    SearchInput,
    SectionHeader,
    SortControl,
    useInventorySort,
} from "@homelab/ui";
import { Archive, Layers, X } from "lucide-react";
import { useState } from "react";

import { BackupMeter } from "./BackupMeter";
import { BackupRow } from "./BackupRow";
import {
    type BackupFilter,
    backupPriority,
    type BackupTarget,
    matchesBackup,
} from "./backupTargets";
import type { BackupsSource } from "./useBackups";

const filterNames = {
    tasks: "All tasks",
    healthy: "Healthy tasks",
    running: "Running tasks",
    attention: "Tasks needing attention",
    unknown: "Unknown task status",
    snapshots: "All snapshot groups",
    verified: "With verified snapshots",
    unverified: "With unverified snapshots",
    failed: "With failed verification",
    protected: "With protected snapshots",
};

/** Present tasks and retained copies together, without requiring a tab switch.
 * @param props - Combined observations and the route's selection action.
 * @returns Summary filters, independent read feedback and a virtualized directory.
 */
export function BackupsPanel({
    source,
    onSelect,
}: {
    readonly source: BackupsSource;
    readonly onSelect: (row: BackupTarget) => void;
}) {
    const [filter, setFilter] = useState<BackupFilter>();
    const [search, setSearch] = useState("");
    const query = search.trim().toLowerCase();
    const rows = source.targets.filter((row) => matchesBackup(row, filter, query));
    const { ordered, control } = useInventorySort(rows, [
        { label: "Priority", value: backupPriority },
        { label: "Name", value: (row) => row.title },
        { label: "Last success", value: (row) => row.task?.lastSuccessAt ?? null },
        { label: "Latest snapshot", value: (row) => row.group?.latestAt ?? null },
        { label: "Logical size", value: (row) => row.group?.latestSizeBytes ?? null },
        { label: "Snapshots", value: (row) => row.group?.snapshotCount ?? null },
    ]);
    const pending = source.jobs.query.isPending || source.catalog.query.isPending;
    const failed = source.jobs.query.isError && source.catalog.query.isError;
    return (
        <div className="backup-workspace">
            <div className="backup-meters">
                {(["tasks", "snapshots"] as const).map((kind) => (
                    <BackupMeter
                        key={kind}
                        source={source}
                        kind={kind}
                        filter={filter}
                        onFilter={(next) => setFilter(next === filter ? undefined : next)}
                    />
                ))}
            </div>
            {(source.targets.length > 0 || filter || query) && (
                <div className="backup-tools @container/backup-tools space-y-3 border-y border-primary-700 px-4 py-3 sm:px-5">
                    <div className="flex flex-wrap items-center gap-x-2 gap-y-3 [reading-flow:flex-visual] @max-[14rem]/backup-tools:gap-x-1">
                        <div className="min-w-0 flex-1">
                            <SectionHeader
                                icon={Layers}
                                title="Targets"
                                badge={
                                    <span
                                        aria-live="polite"
                                        className="text-xs text-primary-400 tabular-nums"
                                    >
                                        {rows.length}
                                    </span>
                                }
                            />
                        </div>
                        <SearchInput
                            label="Search backup targets"
                            value={search}
                            onChange={setSearch}
                            placeholder="Search targets…"
                            className="order-last w-full @min-[28rem]/backup-tools:order-0 @min-[28rem]/backup-tools:w-48 @min-[40rem]/backup-tools:w-60"
                        />
                        <div className="flex w-23 @min-[35rem]/backup-tools:w-48">
                            <SortControl label="backup targets" {...control} />
                        </div>
                    </div>
                    {filter && (
                        <Button
                            variant="secondary"
                            size="sm"
                            onClick={() => setFilter(undefined)}
                            aria-label={"Clear filter: " + filterNames[filter]}
                        >
                            {filterNames[filter]}
                            <X size={14} aria-hidden="true" />
                        </Button>
                    )}
                </div>
            )}
            {rows.length > 0 ? (
                <ScrollList
                    label="Backup targets"
                    rows={ordered}
                    getKey={(row) => row.key}
                    triggerPrefix="backup-target"
                    framed
                    className="rounded-none border-0 bg-transparent"
                    renderItem={(row) => <BackupRow row={row} onSelect={onSelect} />}
                />
            ) : (
                !pending &&
                !failed && (
                    <div className="p-4 sm:p-5">
                        <EmptyState
                            icon={Archive}
                            message={
                                filter || query
                                    ? "No targets match this filter."
                                    : "No backup targets reported."
                            }
                        />
                    </div>
                )
            )}
        </div>
    );
}
