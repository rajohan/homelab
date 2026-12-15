import type { BackupSnapshot } from "@homelab/contracts/backups";
import {
    DetailEntry,
    DetailFacts,
    formatMetric,
    type InfiniteScrollContinuation,
    ScrollList,
    Timestamp,
} from "@homelab/ui";

import { SnapshotStatus } from "./SnapshotStatus";

/**
 * Present read-only snapshot rows without treating retained mutable state as current.
 * @returns A paginated metadata list whose health and protection share one availability boundary.
 */
export function SnapshotList({
    snapshots,
    unavailable,
    continuation,
}: {
    readonly snapshots: readonly BackupSnapshot[];
    readonly unavailable: boolean;
    readonly continuation?: InfiniteScrollContinuation;
}) {
    const protection = (value: boolean) => {
        if (unavailable) return "Unknown";
        return value ? "Yes" : "No";
    };
    return (
        <ScrollList
            label="Backup snapshots"
            rows={snapshots}
            getKey={(row) => row.id}
            {...(continuation ? { continuation } : {})}
            className="@container/entries"
            framed
            itemClassName="p-3 sm:px-4"
            renderItem={(row) => (
                <DetailEntry
                    name={<Timestamp value={row.createdAt} />}
                    accessory={<SnapshotStatus snapshot={row} stale={unavailable} />}
                >
                    <DetailFacts
                        layout="inline"
                        items={[
                            {
                                label: "Logical size",
                                value: formatMetric(row.sizeBytes, "bytes"),
                            },
                            {
                                label: "Protected",
                                value: protection(row.protected),
                            },
                        ]}
                    />
                </DetailEntry>
            )}
        />
    );
}
