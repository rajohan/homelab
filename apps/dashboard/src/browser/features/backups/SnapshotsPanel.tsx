import {
    EmptyState,
    FeedRow,
    formatMetric,
    QueryStatus,
    ScrollList,
    SectionPanel,
    SummaryStrip,
    Timestamp,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Archive, Layers } from "lucide-react";
import { useState } from "react";

import { ObservationBadge } from "../operations/ObservationBadge";
import { backupCatalogQuery } from "./backupCatalogQuery";
import { SnapshotDetails } from "./SnapshotDetails";

/**
 * Keep snapshot inventory separate from backup/verification tasks that have no archive size.
 * @returns Logical snapshot sizes, counts and row-opened snapshot details.
 */
export function SnapshotsPanel() {
    const [selected, setSelected] = useState<string | null>(null);
    const query = useQuery(backupCatalogQuery);
    const data = query.data;
    const stale = !data?.configured || query.isError || (data?.stale ?? true);
    const groups = data?.inventory?.groups ?? [];
    const group = groups.find((row) => row.id === selected);
    return (
        <SectionPanel
            title="Snapshots"
            icon={Layers}
            badge={
                data && (
                    <ObservationBadge
                        configured={data?.configured ?? true}
                        available={Boolean(data?.inventory)}
                        stale={stale}
                    />
                )
            }
        >
            <QueryStatus query={query} label="Loading backup snapshots…" />
            {data?.inventory && (
                <SummaryStrip
                    label="Retained backup inventory"
                    items={[
                        { label: "Backup groups", value: groups.length },
                        {
                            label: "Snapshots",
                            value: groups.reduce(
                                (total, row) => total + row.snapshotCount,
                                0
                            ),
                        },
                    ]}
                />
            )}
            {groups.length > 0 ? (
                <ScrollList
                    label="Backup groups"
                    rows={groups.toSorted((a, b) =>
                        a.name.localeCompare(b.name, undefined, { numeric: true })
                    )}
                    getKey={(row) => row.id}
                    framed
                    renderItem={(row) => (
                        <FeedRow
                            icon={<Archive className="text-accent-300" />}
                            render={({ className, children }) => (
                                <button
                                    type="button"
                                    className={className}
                                    aria-label={`Inspect snapshots for ${row.name}`}
                                    onClick={() => setSelected(row.id)}
                                >
                                    {children}
                                </button>
                            )}
                            status={
                                <span className="flex flex-col items-end gap-0.5 tabular-nums @max-[14rem]/row:items-start">
                                    <span
                                        className="font-medium"
                                        title="Latest logical size before deduplication"
                                    >
                                        <span className="sr-only">
                                            Latest logical size{" "}
                                        </span>
                                        {formatMetric(row.latestSizeBytes, "bytes")}
                                    </span>
                                    <span className="text-xs text-primary-400">
                                        {row.snapshotCount}{" "}
                                        {row.snapshotCount === 1
                                            ? "snapshot"
                                            : "snapshots"}
                                    </span>
                                </span>
                            }
                            detail={
                                <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs leading-5 text-primary-400">
                                    <span>
                                        {[row.datastore, row.namespace]
                                            .filter(Boolean)
                                            .join(" / ")}
                                    </span>
                                    <span>
                                        <span className="sr-only">Latest snapshot </span>
                                        <Timestamp value={row.latestAt} />
                                    </span>
                                </span>
                            }
                        >
                            <span className="font-medium">{row.name}</span>
                        </FeedRow>
                    )}
                />
            ) : (
                !query.isPending &&
                !query.isError && (
                    <EmptyState message="No snapshot inventory is available." />
                )
            )}
            {group && (
                <SnapshotDetails
                    key={group.id}
                    group={group}
                    stale={stale}
                    onClose={() => setSelected(null)}
                />
            )}
        </SectionPanel>
    );
}
