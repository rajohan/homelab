import type {
    FilesystemMetric,
    InfrastructureHost,
} from "@homelab/contracts/infrastructure";
import { formatMetric, utilization } from "@homelab/ui";

import { CapacityStrip } from "./CapacityStrip";

/**
 * Keep the CPU percentage, memory source and system filesystem consistent between machines.
 * @param props - The machine and its own root volume from the same inventory snapshot.
 * @returns Readings suitable for a physical machine or a guest row.
 */
export function HostCapacity({
    host,
    volume,
    stale,
    dial = false,
}: {
    readonly host: InfrastructureHost;
    readonly volume: FilesystemMetric | undefined;
    readonly stale: boolean;
    readonly dial?: boolean;
}) {
    const cpu = stale ? null : host.cpuPercent;
    const memory = stale ? null : host.memoryUsed;
    const used = stale ? null : (volume?.used ?? null);
    return (
        <>
            <CapacityStrip
                label="CPU"
                dial={dial}
                tone="cpu"
                unit="percent"
                value={cpu}
                percent={cpu}
                note={
                    host.cores === null
                        ? undefined
                        : `${dial ? "" : "on "}${host.cores} ${host.cores === 1 ? "core" : "cores"}`
                }
            />
            <CapacityStrip
                label="Memory"
                dial={dial}
                tone="memory"
                unit="bytes"
                value={memory}
                percent={utilization(memory, host.memoryTotal)}
                note={
                    !stale && host.memoryTotal !== null
                        ? `of ${formatMetric(host.memoryTotal, "bytes")}`
                        : undefined
                }
            />
            <CapacityStrip
                label={
                    volume?.mount === "/" ? "Root disk" : (volume?.mount ?? "System disk")
                }
                dial={dial}
                tone="storage"
                unit="bytes"
                value={used}
                percent={utilization(used, volume?.size ?? null)}
                note={
                    !stale && volume && volume.size !== null
                        ? `of ${formatMetric(volume.size, "bytes")}`
                        : undefined
                }
            />
        </>
    );
}
