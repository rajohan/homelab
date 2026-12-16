import { formatMetric, utilization } from "@homelab/ui";
import { Box, Cpu, RotateCw } from "lucide-react";

import { CapacityStrip } from "../infrastructure/CapacityStrip";
import { ResourceEntry } from "../infrastructure/ResourceEntry";
import { resourceLabel } from "../operations/resourceLabel";
import type { ApplicationEntry } from "./applicationDirectory";
import { ApplicationHealth } from "./ApplicationHealth";
import { ContainerActions } from "./ContainerActions";

/**
 * Align native and managed workloads without giving a metric its own container privileges.
 * @param props - One resolved inventory entry, current worker availability and host capacity.
 * @returns A resource link with per-core CPU values and a reserved, independent control slot.
 */
export function ApplicationRow({
    entry,
    cores,
    stale,
    available,
    onSelect,
}: {
    readonly entry: ApplicationEntry;
    readonly cores: number | null;
    readonly stale: boolean;
    readonly available: boolean;
    readonly onSelect: () => void;
}) {
    const { metric, container } = entry;
    const sample = stale ? null : metric?.resources;
    const cpu = sample?.cpuPercent ?? null;
    const memory = sample?.memoryUsed ?? null;
    const capacity = sample?.memoryCapacity ?? null;
    const maximum = cores !== null && cores > 0 ? 100 * cores : null;
    const image = container?.image.split("@")[0];
    return (
        <ResourceEntry
            id={"inspect-application-" + entry.id}
            name={resourceLabel(entry.name)}
            context={[
                resourceLabel(entry.host),
                resourceLabel(entry.project),
                !metric && container?.containerName,
            ]
                .filter(Boolean)
                .join(" · ")}
            icon={metric?.resourceSource === "native" ? Cpu : Box}
            status={
                <ApplicationHealth entry={entry} stale={stale} available={available} />
            }
            detail={
                <>
                    {image && (
                        <span className="block truncate" title={container?.image}>
                            {image}
                        </span>
                    )}
                    {!metric && container && (
                        <span className="block wrap-anywhere">
                            {container.containerName}
                        </span>
                    )}
                    {metric && (
                        <span className="inline-flex flex-wrap items-center gap-x-1.5">
                            <RotateCw size={12} aria-hidden="true" />
                            Restarts{" "}
                            {stale || metric.restarts === null
                                ? "—"
                                : formatMetric(metric.restarts)}
                        </span>
                    )}
                </>
            }
            onSelect={onSelect}
            controls={
                container ? (
                    <ContainerActions container={container} available={available} />
                ) : null
            }
        >
            {metric ? (
                <>
                    <CapacityStrip
                        label="CPU"
                        tone="cpu"
                        unit="percent"
                        value={cpu}
                        percent={utilization(cpu, maximum)}
                        note={
                            maximum === null
                                ? "Per core"
                                : `of ${formatMetric(maximum, "percent")}`
                        }
                    />
                    <CapacityStrip
                        label="Memory"
                        tone="memory"
                        unit="bytes"
                        value={memory}
                        percent={utilization(memory, capacity)}
                        note={
                            capacity === null
                                ? undefined
                                : `of ${formatMetric(capacity, "bytes")}`
                        }
                    />
                </>
            ) : (
                <span className="text-xs text-primary-400">
                    No monitoring observation
                </span>
            )}
        </ResourceEntry>
    );
}
