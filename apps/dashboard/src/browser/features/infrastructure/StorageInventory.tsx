import type {
    DiskHealthMetric,
    StoragePoolMetric,
} from "@homelab/contracts/infrastructure";
import {
    EmptyState,
    formatMetric,
    InventoryToolbar,
    SortControl,
    useInventorySort,
    utilization,
} from "@homelab/ui";
import { Database, HardDrive, HeartPulse, Thermometer } from "lucide-react";
import { useState } from "react";

import { useInspectorRoute } from "../../layout/useInspectorSelection";
import { resourceLabel } from "../operations/resourceLabel";
import { ViewSearch } from "../operator/ViewSearch";
import { CapacityButton } from "./CapacityButton";
import { CapacityStrip } from "./CapacityStrip";
import { ResourceEntry } from "./ResourceEntry";
import { ResourceStatus } from "./ResourceStatus";
import { StorageDetails } from "./StorageDetails";
import { StoragePools } from "./StoragePools";
import { useInfrastructureSelection } from "./useInfrastructureSelection";

/**
 * Compare logical capacity and SMART health without implying a pool maps to one disk.
 * @param props - Pool observations, disk observations and their common freshness.
 * @returns Independently sortable inventories with one selected availability inspector.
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
    const selection = useInfrastructureSelection("storage");
    useInspectorRoute(selection.id, selection.close);
    const [poolSearch, setPoolSearch] = useState("");
    const [diskSearch, setDiskSearch] = useState("");
    const storage = useInventorySort(
        pools.filter((row) =>
            [row.name, row.node, row.type]
                .join(" ")
                .toLowerCase()
                .includes(poolSearch.trim().toLowerCase())
        ),
        [
            { label: "Pool", value: (row) => row.name },
            { label: "Host", value: (row) => row.node },
            {
                label: "Space used",
                value: (row) => (stale ? null : utilization(row.used, row.size)),
            },
            {
                label: "Remaining",
                value: (row) =>
                    stale || row.used === null || row.size === null || row.size <= 0
                        ? null
                        : row.size - row.used,
            },
            { label: "Status", value: (row) => (stale ? null : row.state) },
        ]
    );
    const drives = useInventorySort(
        disks.filter((row) =>
            [row.host, row.device]
                .join(" ")
                .toLowerCase()
                .includes(diskSearch.trim().toLowerCase())
        ),
        [
            { label: "Host", value: (row) => [row.host, row.device].join(" / ") },
            { label: "Device", value: (row) => row.device },
            { label: "Status", value: (row) => (stale ? null : row.state) },
            { label: "Temperature", value: (row) => (stale ? null : row.temperature) },
            { label: "Endurance used", value: (row) => (stale ? null : row.wearPercent) },
        ]
    );
    return (
        <>
            <InventoryToolbar
                title="Storage pools"
                primary={<CapacityButton />}
                icon={Database}
                order={
                    pools.length > 1 && (
                        <SortControl label="storage pools" {...storage.control} />
                    )
                }
                search={
                    (pools.length > 1 || poolSearch) && (
                        <ViewSearch
                            views={{ section: "pools", order: storage.control }}
                            label="Search storage pools"
                            placeholder="Pool, host, type"
                            value={poolSearch}
                            onChange={setPoolSearch}
                        />
                    )
                }
            />
            <div className="p-4 sm:p-5">
                {storage.ordered.length > 0 ? (
                    <StoragePools
                        pools={storage.ordered}
                        stale={stale}
                        onSelect={selection.select}
                    />
                ) : (
                    <EmptyState
                        icon={Database}
                        title={
                            poolSearch ? "No matching pools" : "No storage pools reported"
                        }
                    />
                )}
            </div>
            <InventoryToolbar
                title="Physical disk health"
                icon={HeartPulse}
                order={
                    disks.length > 1 && (
                        <SortControl label="physical disks" {...drives.control} />
                    )
                }
                search={
                    (disks.length > 1 || diskSearch) && (
                        <ViewSearch
                            views={{ section: "drives", order: drives.control }}
                            label="Search physical disks"
                            placeholder="Device or host…"
                            value={diskSearch}
                            onChange={setDiskSearch}
                        />
                    )
                }
            />
            {drives.ordered.length > 0 ? (
                <ul aria-label="Physical disks" className="divide-y divide-white/9">
                    {drives.ordered.map((row) => {
                        const wear = stale ? null : row.wearPercent;
                        return (
                            <li key={row.id}>
                                <ResourceEntry
                                    id={"inspect-storage-disk:" + row.id}
                                    name={row.device}
                                    context={resourceLabel(row.host)}
                                    icon={HardDrive}
                                    detail={resourceLabel(row.host)}
                                    status={
                                        <ResourceStatus
                                            state={stale ? "unknown" : row.state}
                                        />
                                    }
                                    onSelect={() => selection.select("disk:" + row.id)}
                                >
                                    <span className="inline-flex min-w-0 flex-wrap items-center gap-x-1.5 gap-y-1 self-center text-sm font-medium tabular-nums">
                                        <Thermometer
                                            size={16}
                                            aria-hidden="true"
                                            className="text-primary-400"
                                        />
                                        <span className="sr-only">Temperature</span>
                                        {formatMetric(
                                            stale ? null : row.temperature,
                                            "celsius"
                                        )}
                                    </span>
                                    <CapacityStrip
                                        tone={
                                            wear !== null && wear >= 100
                                                ? "warning"
                                                : "storage"
                                        }
                                        value={wear}
                                        unit="percent"
                                        label="Endurance used"
                                        percent={wear}
                                    />
                                </ResourceEntry>
                            </li>
                        );
                    })}
                </ul>
            ) : (
                <div className="p-4 sm:p-5">
                    <EmptyState
                        icon={HardDrive}
                        title={
                            diskSearch
                                ? "No matching disks"
                                : "No physical disk health reported"
                        }
                    />
                </div>
            )}
            {selection.id && (
                <StorageDetails
                    key={selection.id}
                    stale={stale}
                    pool={pools.find((row) => "pool:" + row.id === selection.id)}
                    disk={disks.find((row) => "disk:" + row.id === selection.id)}
                    onClose={selection.close}
                />
            )}
        </>
    );
}
