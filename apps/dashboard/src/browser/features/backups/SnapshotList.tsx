import type { BackupSnapshot } from "@homelab/contracts/backups";
import {
    formatMetric,
    type InfiniteScrollContinuation,
    ScrollList,
    Timestamp,
} from "@homelab/ui";
import { LockKeyhole, LockKeyholeOpen } from "lucide-react";

import { SnapshotStatus } from "./SnapshotStatus";

/** Keep dates, logical size and both independent PBS states in the same compact row.
 * @param props - Retained copies, mutable state availability and the next page.
 * @returns The virtualized history inside the inspector's scroll area.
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
    return (
        <ScrollList
            label="Backup snapshots"
            rows={snapshots}
            getKey={(row) => row.id}
            {...(continuation ? { continuation } : {})}
            framed
            className="@container/copies"
            itemClassName="p-3 sm:px-4"
            renderItem={(row) => {
                const Icon = row.protected ? LockKeyhole : LockKeyholeOpen;
                return (
                    <div className="flex flex-wrap items-start justify-between gap-x-2 gap-y-1 text-sm">
                        <div className="min-w-0 flex-1 basis-32">
                            <Timestamp value={row.createdAt} className="font-medium" />
                            <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-primary-400">
                                <span
                                    className="tabular-nums"
                                    title="Logical size before deduplication"
                                >
                                    {formatMetric(row.sizeBytes, "bytes")}
                                </span>
                                {unavailable ? (
                                    <span>Protection unknown</span>
                                ) : (
                                    <span
                                        className={`inline-flex items-center gap-1 ${row.protected ? "text-accent-300" : ""}`}
                                    >
                                        <Icon size={13} aria-hidden="true" />
                                        {row.protected ? "Protected" : "Unprotected"}
                                    </span>
                                )}
                            </div>
                        </div>
                        <SnapshotStatus snapshot={row} stale={unavailable} />
                    </div>
                );
            }}
        />
    );
}
