import type { BackupSnapshot } from "@homelab/contracts/backups";
import {
    DropdownMenu,
    formatDateTime,
    formatMetric,
    type InfiniteScrollContinuation,
    ScrollList,
    Timestamp,
} from "@homelab/ui";
import { LockKeyhole, LockKeyholeOpen, ShieldCheck } from "lucide-react";

import type { BackupReview } from "./BackupActionDialog";
import { SnapshotStatus } from "./SnapshotStatus";

/** Keep dates, logical size and both independent PBS states in the same compact row.
 * @param props - Retained copies, mutable state availability and the next page.
 * @returns The virtualized history inside the inspector's scroll area.
 */
export function SnapshotList({
    snapshots,
    onReview,
    disabled,
    unavailable,
    continuation,
}: {
    readonly snapshots: readonly BackupSnapshot[];
    readonly onReview: ((review: BackupReview) => void) | undefined;
    readonly disabled: boolean;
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
                    <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-2 text-sm">
                        <div className="flex min-w-0 flex-wrap items-center justify-between gap-x-2 gap-y-1">
                            <div className="min-w-0 flex-1 basis-32">
                                <Timestamp
                                    value={row.createdAt}
                                    className="font-medium"
                                />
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
                        {onReview && (
                            <DropdownMenu
                                label={
                                    "Actions for snapshot from " +
                                    formatDateTime(row.createdAt)
                                }
                                disabled={disabled}
                                actions={[
                                    {
                                        id: "verify",
                                        label: "Verify snapshot",
                                        icon: ShieldCheck,
                                        onSelect: () =>
                                            onReview({
                                                operation: "verify",
                                                createdAt: row.createdAt,
                                            }),
                                    },
                                    {
                                        id: "protect",
                                        label: row.protected
                                            ? "Remove protection"
                                            : "Protect snapshot",
                                        icon: row.protected
                                            ? LockKeyholeOpen
                                            : LockKeyhole,
                                        danger: row.protected,
                                        onSelect: () =>
                                            onReview({
                                                operation: row.protected
                                                    ? "unprotect"
                                                    : "protect",
                                                createdAt: row.createdAt,
                                            }),
                                    },
                                ]}
                            />
                        )}
                    </div>
                );
            }}
        />
    );
}
