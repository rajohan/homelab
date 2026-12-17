import { DetailFacts, EmptyState, Inspector, QueryStatus, Timestamp } from "@homelab/ui";
import { Archive } from "lucide-react";

import { resourceLabel } from "../operations/resourceLabel";
import { useBackupInventory } from "./backupInventoryQuery";
import { BackupStatus } from "./BackupStatus";

/** Inspect one backup observation without changing the current workspace.
 * @param props - Monitored task and return action.
 * @returns The inventory timestamps and freshness-aware status.
 */
export function BackupDetails({
    id,
    onClose,
}: {
    readonly id: string;
    readonly onClose: () => void;
}) {
    const { query, rows, stale } = useBackupInventory();
    const row = rows.find((item) => item.id === id);
    return (
        <Inspector
            title={row?.task ?? "Backup details"}
            icon={Archive}
            onClose={onClose}
            titleAccessory={row && <BackupStatus state={stale ? "unknown" : row.state} />}
        >
            <QueryStatus query={query} label="Loading backup status…" />
            {row ? (
                <DetailFacts
                    items={[
                        { label: "Host", value: resourceLabel(row.host) },
                        {
                            label: "Last success",
                            value: row.lastSuccessAt ? (
                                <Timestamp value={row.lastSuccessAt} />
                            ) : (
                                "Not reported"
                            ),
                        },
                        {
                            label: "Last failure",
                            value: row.lastFailureAt ? (
                                <Timestamp value={row.lastFailureAt} />
                            ) : (
                                "Not reported"
                            ),
                        },
                    ]}
                />
            ) : (
                query.isSuccess && (
                    <EmptyState message="This backup task is no longer in the inventory." />
                )
            )}
        </Inspector>
    );
}
