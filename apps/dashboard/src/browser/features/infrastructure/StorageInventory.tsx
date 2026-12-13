import type {
    DiskHealthMetric,
    StoragePoolMetric,
} from "@homelab/contracts/infrastructure";
import { DetailEntry, DetailFacts, DetailList, formatMetric } from "@homelab/ui";
import { HeartPulse } from "lucide-react";

import { ResourceStatus } from "./ResourceStatus";
import { StoragePools } from "./StoragePools";

/**
 * Keep logical pool capacity and physical disk health separate to avoid double-counting storage.
 * @returns PVE storage and SMART health as responsive resource lists.
 */
export function StorageInventory({
    stale,
    pools,
    disks,
}: {
    readonly stale: boolean;
    readonly pools: readonly StoragePoolMetric[];
    readonly disks: readonly DiskHealthMetric[];
}) {
    return (
        <>
            <StoragePools pools={pools} stale={stale} />
            <DetailList
                panel
                icon={HeartPulse}
                title="Physical disk health"
                rows={disks}
                getKey={(row) => row.id}
                showSort={false}
                sorts={[{ label: "Disk", value: (row) => `${row.host} ${row.device}` }]}
                empty="No physical disk health reported."
                render={(row) => (
                    <DetailEntry
                        name={row.device}
                        description={row.host}
                        accessory={
                            <ResourceStatus state={stale ? "unknown" : row.state} />
                        }
                    >
                        <DetailFacts
                            layout="inline"
                            items={[
                                {
                                    label: "Temperature",
                                    value: formatMetric(
                                        stale ? null : row.temperature,
                                        "celsius"
                                    ),
                                },
                                {
                                    label: "Endurance used",
                                    value: formatMetric(
                                        stale ? null : row.wearPercent,
                                        "percent"
                                    ),
                                },
                            ]}
                        />
                    </DetailEntry>
                )}
            />
        </>
    );
}
