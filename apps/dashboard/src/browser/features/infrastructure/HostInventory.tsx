import type {
    FilesystemMetric,
    InfrastructureHost,
} from "@homelab/contracts/infrastructure";
import {
    EmptyState,
    InventoryToolbar,
    OpenArrow,
    SortControl,
    useInventorySort,
    utilization,
} from "@homelab/ui";
import { Box, Cpu, Layers, Monitor, Network, Server } from "lucide-react";
import { useState } from "react";

import { InventoryFilters } from "../operations/InventoryFilters";
import { resourceLabel } from "../operations/resourceLabel";
import { choice } from "../operator/savedViews";
import { ViewSearch } from "../operator/ViewSearch";
import { HostCapacity } from "./HostCapacity";
import { ResourceEntry } from "./ResourceEntry";
import { ResourceStatus } from "./ResourceStatus";
import { systemFilesystem } from "./systemFilesystem";

const memoryLabels = {
    guest: "Guest memory",
    hypervisor: "Hypervisor memory",
    unavailable: "Memory unavailable",
};
const kinds = {
    node: "Proxmox node",
    host: "Physical host",
    vm: "VM",
    container: "Container",
};
type Scope = "all" | "physical" | "vm" | "container";

/**
 * Compare physical capacity and inspect the guests under each node.
 * @param props - Machines and filesystem observations from the same snapshot.
 * @returns Searchable host cards and guest lists with sorting within each group.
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
    const [scope, setScope] = useState<Scope>("all");
    const [search, setSearch] = useState("");
    const term = search.trim().toLowerCase();
    const volumes = Map.groupBy(filesystems, (volume) => volume.host);
    const sources = hosts
        .filter((host) =>
            [host.host, host.name, host.guestId, host.node, kinds[host.kind]]
                .join(" ")
                .toLowerCase()
                .includes(term)
        )
        .map((host) => ({
            host,
            kind: host.kind === "node" || host.kind === "host" ? "physical" : host.kind,
            volume: systemFilesystem(
                host.host,
                host.host === null ? [] : (volumes.get(host.host) ?? [])
            ),
        }));
    const { ordered, control } = useInventorySort(
        sources.filter((row) => scope === "all" || row.kind === scope),
        [
            { label: "Name", value: (row) => row.host.name },
            { label: "Status", value: (row) => (stale ? null : row.host.state) },
            { label: "CPU", value: (row) => (stale ? null : row.host.cpuPercent) },
            {
                label: "Memory %",
                value: (row) =>
                    stale ? null : utilization(row.host.memoryUsed, row.host.memoryTotal),
            },
            {
                label: "Disk %",
                value: (row) =>
                    stale
                        ? null
                        : utilization(row.volume?.used ?? null, row.volume?.size ?? null),
            },
            { label: "Guest ID", value: (row) => row.host.guestId },
        ]
    );
    const physical = ordered.filter((row) => row.kind === "physical");
    const guests = Map.groupBy(
        ordered.filter((row) => row.kind !== "physical"),
        (row) => row.host.node
    );
    return (
        <>
            <InventoryToolbar
                title="Hosts and guests"
                icon={Server}
                search={
                    <ViewSearch
                        views={{
                            section: "hosts",
                            order: control,
                            choices: {
                                scope: choice(
                                    scope,
                                    ["all", "vm", "physical", "container"],
                                    setScope
                                ),
                            },
                        }}
                        label="Search hosts and guests"
                        value={search}
                        onChange={setSearch}
                        placeholder="Name, node, ID"
                    />
                }
                order={<SortControl label="hosts within each group" {...control} />}
            >
                <InventoryFilters<Scope>
                    label="System type"
                    value={scope}
                    onChange={setScope}
                    items={[
                        {
                            id: "all",
                            label: "All systems",
                            count: sources.length,
                            icon: Network,
                        },
                        {
                            id: "physical",
                            label: "Physical",
                            count: sources.filter((row) => row.kind === "physical")
                                .length,
                            icon: Server,
                        },
                        {
                            id: "vm",
                            label: "VMs",
                            count: sources.filter((row) => row.kind === "vm").length,
                            icon: Monitor,
                        },
                        {
                            id: "container",
                            label: "Containers",
                            count: sources.filter((row) => row.kind === "container")
                                .length,
                            icon: Box,
                        },
                    ]}
                />
            </InventoryToolbar>
            {physical.length > 0 && (
                <ul
                    aria-label="Physical host readings"
                    className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,21rem),1fr))] gap-3 p-4 sm:p-5"
                >
                    {physical.map(({ host, volume }) => (
                        <li key={host.id} className="min-w-0">
                            <button
                                type="button"
                                id={"inspect-host-" + host.id}
                                onClick={() => onSelect(host)}
                                className="resource-card @container/dial"
                                aria-label={`Inspect ${resourceLabel(host.name)}`}
                                aria-describedby={[
                                    "host-identity-" + host.id,
                                    "host-readings-" + host.id,
                                ].join(" ")}
                            >
                                <span
                                    className="resource-heading"
                                    id={"host-identity-" + host.id}
                                >
                                    {host.kind === "node" ? (
                                        <Server aria-hidden="true" size={19} />
                                    ) : (
                                        <Cpu aria-hidden="true" size={19} />
                                    )}
                                    <span className="min-w-0">
                                        <span className="block text-base font-semibold tracking-tight wrap-anywhere">
                                            {resourceLabel(host.name)}
                                        </span>
                                        <span className="mt-0.5 block text-xs text-primary-400">
                                            {kinds[host.kind]}
                                        </span>
                                    </span>
                                    <ResourceStatus
                                        state={stale ? "unknown" : host.state}
                                    />
                                    <OpenArrow className="text-primary-400" />
                                </span>
                                <span
                                    id={"host-readings-" + host.id}
                                    className="mt-4 grid min-w-0 grid-cols-3 gap-x-2 gap-y-1 @max-[14rem]/dial:gap-x-1"
                                >
                                    <HostCapacity
                                        host={host}
                                        volume={volume}
                                        stale={stale}
                                        dial
                                    />
                                </span>
                            </button>
                        </li>
                    ))}
                </ul>
            )}
            {Array.from(guests, ([node, rows]) => (
                <section key={node ?? ""}>
                    <h3 className="resource-subheading">
                        <Layers aria-hidden="true" size={17} />
                        <span>
                            {node
                                ? `Guests on ${resourceLabel(node)}`
                                : "Guests without a reported node"}
                        </span>
                        <span className="text-xs font-normal text-primary-400 tabular-nums">
                            {rows.length}
                        </span>
                    </h3>
                    <ul className="divide-y divide-white/9">
                        {rows.map(({ host, volume }) => (
                            <li key={host.id}>
                                <ResourceEntry
                                    id={"inspect-host-" + host.id}
                                    name={resourceLabel(host.name)}
                                    icon={host.kind === "vm" ? Monitor : Box}
                                    detail={[
                                        `${kinds[host.kind]} ${host.guestId ?? ""}`.trim(),
                                        stale
                                            ? undefined
                                            : memoryLabels[host.memorySource],
                                    ]
                                        .filter(Boolean)
                                        .join(" · ")}
                                    status={
                                        <ResourceStatus
                                            state={stale ? "unknown" : host.state}
                                        />
                                    }
                                    onSelect={() => onSelect(host)}
                                >
                                    <HostCapacity
                                        host={host}
                                        volume={volume}
                                        stale={stale}
                                    />
                                </ResourceEntry>
                            </li>
                        ))}
                    </ul>
                </section>
            ))}
            {ordered.length === 0 && (
                <div className="p-4 sm:p-5">
                    <EmptyState
                        icon={Server}
                        title={
                            hosts.length > 0
                                ? "No matching hosts or guests"
                                : "No hosts or guests reported"
                        }
                    />
                </div>
            )}
        </>
    );
}
