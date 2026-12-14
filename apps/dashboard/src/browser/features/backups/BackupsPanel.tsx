import {
    EmptyState,
    ErrorNotice,
    formatDateTime,
    GroupedDirectory,
    LoadingState,
    SectionPanel,
    SummaryStrip,
} from "@homelab/ui";
import { Archive } from "lucide-react";

import { ObservationBadge } from "../operations/ObservationBadge";
import { useBackupInventory } from "./backupInventoryQuery";
import { BackupStatus } from "./BackupStatus";

const metrics = [
    ["healthy", "Healthy", "positive"],
    ["running", "Running", "info"],
    ["attention", "Needs attention", "warning"],
    ["unknown", "Unknown", "warning"],
] as const;

/**
 * Present backup and verification observations without granting archive or restore access.
 * @returns Independent freshness, status totals and tasks grouped by host.
 */
export function BackupsPanel() {
    const { query, rows, stale, counts } = useBackupInventory();
    const data = query.data;
    const items = metrics.map(([key, label, tone]) => ({
        label,
        tone,
        value: stale && key !== "unknown" ? "—" : counts[key],
    }));
    return (
        <SectionPanel
            title="Protection"
            icon={Archive}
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
            {query.isPending && <LoadingState label="Loading backup status…" />}
            {query.isError && <ErrorNotice error={query.error} />}
            {data && (
                <>
                    {rows.length > 0 && (
                        <SummaryStrip label="Backup job status" items={items} />
                    )}
                    {rows.length > 0 ? (
                        <GroupedDirectory
                            items={rows}
                            group={(row) => row.host}
                            getKey={(row) => row.id}
                            name={(row) => row.task}
                            detail={(row) => (
                                <>
                                    Last success{" "}
                                    {row.lastSuccessAt
                                        ? formatDateTime(row.lastSuccessAt)
                                        : "not reported"}
                                    {row.lastFailureAt && (
                                        <span className="block">
                                            Last failure{" "}
                                            {formatDateTime(row.lastFailureAt)}
                                        </span>
                                    )}
                                </>
                            )}
                            status={(row) => (
                                <BackupStatus state={stale ? "unknown" : row.state} />
                            )}
                        />
                    ) : (
                        <EmptyState
                            icon={Archive}
                            title="No backup observations available"
                            description={
                                data.configured
                                    ? "Backup tasks appear after the first observation."
                                    : "Backup monitoring is not configured."
                            }
                        />
                    )}
                </>
            )}
        </SectionPanel>
    );
}
