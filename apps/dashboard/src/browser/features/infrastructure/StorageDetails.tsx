import type {
    DiskHealthMetric,
    StoragePoolMetric,
} from "@homelab/contracts/infrastructure";
import {
    DetailFacts,
    DetailSection,
    EmptyState,
    formatMetric,
    Inspector,
} from "@homelab/ui";
import { Database, HardDrive, HeartPulse, History } from "lucide-react";

import { resourceLabel, storageTypeLabel } from "../operations/resourceLabel";
import { AskMira } from "../operator/AskMira";
import { AvailabilityReadings } from "./AvailabilityReadings";
import { CapacityForecast } from "./CapacityForecast";
import { PoolCapacity } from "./PoolCapacity";
import { ResourceStatus } from "./ResourceStatus";

/**
 * Inspect the chosen pool or physical device without losing the inventory filters.
 * @param props - The latest matching resource or neither if its identifier disappeared.
 * @returns Current capacity or SMART readings and that resource's own timeline.
 */
export function StorageDetails({
    pool,
    disk,
    stale,
    onClose,
}: {
    readonly pool: StoragePoolMetric | undefined;
    readonly disk: DiskHealthMetric | undefined;
    readonly stale: boolean;
    readonly onClose: () => void;
}) {
    const item = pool ?? disk;
    return (
        <Inspector
            navigation={
                item && (
                    <AskMira
                        subject={{
                            kind: "storage",
                            id: item.id,
                            name: pool?.name ?? disk?.device ?? "Storage",
                            host: pool?.node ?? disk?.host,
                            status: stale ? "unknown" : item.state,
                        }}
                    />
                )
            }
            title={pool ? resourceLabel(pool.name) : (disk?.device ?? "Storage details")}
            compactTitle="Storage"
            description={
                pool
                    ? `${resourceLabel(pool.node)} · ${storageTypeLabel(pool.type)}`
                    : resourceLabel(disk?.host)
            }
            icon={disk ? HardDrive : Database}
            onClose={onClose}
            returnTo="storage"
            titleAccessory={
                item && <ResourceStatus state={stale ? "unknown" : item.state} />
            }
        >
            {item ? (
                <div className="space-y-5">
                    {pool && (
                        <DetailSection icon={Database} title="Capacity">
                            <PoolCapacity pool={pool} stale={stale} />
                            <CapacityForecast poolId={pool.id} />
                        </DetailSection>
                    )}
                    {disk && (
                        <DetailSection icon={HeartPulse} title="Physical disk health">
                            <DetailFacts
                                layout="inline"
                                items={[
                                    {
                                        label: "Temperature",
                                        value: formatMetric(
                                            stale ? null : disk.temperature,
                                            "celsius"
                                        ),
                                    },
                                    {
                                        label: "Endurance used",
                                        value: formatMetric(
                                            stale ? null : disk.wearPercent,
                                            "percent"
                                        ),
                                    },
                                ]}
                            />
                        </DetailSection>
                    )}
                    <DetailSection framed={false} title="Availability" icon={History}>
                        <AvailabilityReadings
                            kind={pool ? "storage" : "diskHealth"}
                            id={item.id}
                        />
                    </DetailSection>
                </div>
            ) : (
                <EmptyState message="This storage resource is no longer in the inventory." />
            )}
        </Inspector>
    );
}
