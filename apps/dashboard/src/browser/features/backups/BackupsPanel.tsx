import {
    buttonStyles,
    EmptyState,
    GroupedDirectory,
    QueryStatus,
    SectionPanel,
    SummaryStrip,
    Timestamp,
} from "@homelab/ui";
import { Link, useSearch } from "@tanstack/react-router";
import { Archive, List } from "lucide-react";
import * as v from "valibot";

import { backupLocation } from "../operations/inventoryLocation";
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
    const { backup } = v.parse(backupLocation, useSearch({ from: "/backups" }));
    const visible = backup ? rows.filter((row) => row.id === backup) : rows;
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
            <QueryStatus query={query} label="Loading backup status…" />
            {data && (
                <>
                    {rows.length > 0 && (
                        <SummaryStrip label="Backup job status" items={items} />
                    )}
                    {backup && (
                        <Link
                            to="/backups"
                            search={{}}
                            hash="protection"
                            replace
                            resetScroll={false}
                            hashScrollIntoView={false}
                            className={buttonStyles({
                                variant: "secondary",
                                size: "sm",
                                className: "self-start",
                            })}
                        >
                            <List size={16} aria-hidden="true" />
                            Show all backup tasks
                        </Link>
                    )}
                    {visible.length > 0 && (
                        <GroupedDirectory
                            items={visible}
                            group={(row) => row.host}
                            getKey={(row) => row.id}
                            name={(row) => row.task}
                            detail={(row) => (
                                <>
                                    Last success{" "}
                                    {row.lastSuccessAt ? (
                                        <Timestamp value={row.lastSuccessAt} />
                                    ) : (
                                        "not reported"
                                    )}
                                    {row.lastFailureAt && (
                                        <span className="block">
                                            Last failure{" "}
                                            <Timestamp value={row.lastFailureAt} />
                                        </span>
                                    )}
                                </>
                            )}
                            status={(row) => (
                                <BackupStatus state={stale ? "unknown" : row.state} />
                            )}
                        />
                    )}
                    {visible.length === 0 && backup && (
                        <EmptyState message="This backup task is no longer in the inventory." />
                    )}
                    {visible.length === 0 && !backup && (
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
