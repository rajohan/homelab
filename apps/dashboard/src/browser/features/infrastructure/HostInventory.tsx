import type {
    FilesystemMetric,
    InfrastructureHost,
} from "@homelab/contracts/infrastructure";
import { compareTableValues } from "@homelab/contracts/tableSort";
import { EmptyState, GroupedDirectory, SectionPanel, SummaryStrip } from "@homelab/ui";
import { Server } from "lucide-react";

import { resourceLabel } from "../operations/resourceLabel";
import { HostReadings } from "./HostReadings";
import { HostShelf } from "./HostShelf";
import { ResourceStatus } from "./ResourceStatus";

const memoryLabels = {
    guest: "Inside guest / OS",
    hypervisor: "Hypervisor reported",
    unavailable: "Not reported",
};

/**
 * Show every hypervisor, guest and additional monitored host with explicit resource sources.
 * @returns Host and guest counts, name-ordered resource readings and access to host details.
 */
export function HostInventory({
    hosts,
    filesystems,
    onSelect,
    stale,
}: {
    readonly stale: boolean;
    readonly hosts: readonly InfrastructureHost[];
    readonly filesystems: readonly FilesystemMetric[];
    readonly onSelect: (host: InfrastructureHost) => void;
}) {
    const rows = hosts.toSorted((a, b) =>
        compareTableValues(a.name, b.name, "ascending")
    );
    const vms = hosts.filter((host) => host.kind === "vm").length;
    const containers = hosts.filter((host) => host.kind === "container").length;
    const physical = hosts.length - vms - containers;
    return (
        <SectionPanel icon={Server} title="Hosts and guests">
            <SummaryStrip
                label="Host and guest counts"
                items={[
                    { label: physical === 1 ? "Host" : "Hosts", value: physical },
                    { label: vms === 1 ? "VM" : "VMs", value: vms },
                    {
                        label: containers === 1 ? "Container" : "Containers",
                        value: containers,
                    },
                ]}
            />
            {rows.length > 0 ? (
                <div className="space-y-5 pt-2 sm:pt-3">
                    <HostShelf
                        compact
                        filesystems={filesystems}
                        hosts={rows.filter(
                            (host) => host.kind === "node" || host.kind === "host"
                        )}
                        stale={stale}
                        onSelect={onSelect}
                    />
                    <GroupedDirectory
                        triggerPrefix="inspect-host"
                        ordered
                        items={rows.filter(
                            (host) => host.kind !== "node" && host.kind !== "host"
                        )}
                        group={(host) => host.node ?? ""}
                        groupLabel={(node) =>
                            node
                                ? `Guests on ${resourceLabel(node)}`
                                : "Guests without a reported node"
                        }
                        getKey={(host) => host.id}
                        name={(host) => resourceLabel(host.name)}
                        detail={(host) =>
                            [
                                `${host.kind === "vm" ? "VM" : "Container"} ${host.guestId ?? ""}`.trim(),
                                memoryLabels[host.memorySource],
                            ].join(" · ")
                        }
                        readings={(host) => (
                            <HostReadings
                                host={host}
                                filesystems={filesystems}
                                stale={stale}
                            />
                        )}
                        status={(host) => (
                            <ResourceStatus state={stale ? "unknown" : host.state} />
                        )}
                        onSelect={onSelect}
                    />
                </div>
            ) : (
                <EmptyState message="No hosts or guests reported." />
            )}
        </SectionPanel>
    );
}
