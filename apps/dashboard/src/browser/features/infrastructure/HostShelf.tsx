import type {
    FilesystemMetric,
    InfrastructureHost,
} from "@homelab/contracts/infrastructure";
import { OpenArrow, SectionIcon } from "@homelab/ui";
import { Cpu, Server } from "lucide-react";

import { resourceLabel } from "../operations/resourceLabel";
import { HostReadings } from "./HostReadings";
import { ResourceStatus } from "./ResourceStatus";

/** Compare physical machines on the same CPU and memory scales, with direct access to the host inspector.
 * @returns A set of measured host panels arranged by available width.
 */
export function HostShelf({
    hosts,
    filesystems,
    stale,
    onSelect,
    compact = false,
}: {
    readonly compact?: boolean;
    readonly filesystems: readonly FilesystemMetric[];
    readonly hosts: readonly InfrastructureHost[];
    readonly stale: boolean;
    readonly onSelect: (host: InfrastructureHost) => void;
}) {
    return (
        <ul
            aria-label="Physical host readings"
            className={
                compact
                    ? "grid min-w-0 grid-cols-[repeat(auto-fit,minmax(min(100%,22rem),1fr))] items-start gap-x-6 gap-y-4"
                    : "grid grid-cols-[repeat(auto-fit,minmax(min(100%,21rem),1fr))] gap-3"
            }
        >
            {hosts.map((host) => (
                <li
                    key={host.id}
                    className={
                        compact
                            ? "min-w-0"
                            : "min-w-0 rounded-xl border border-primary-700 bg-surface-card p-4 has-data-inspected:border-accent-400 has-data-inspected:ring-1 has-data-inspected:ring-accent-400/40 sm:p-5"
                    }
                >
                    <div className="@container/host flex items-start gap-3">
                        <SectionIcon
                            icon={host.kind === "node" ? Server : Cpu}
                            className="h-7"
                        />
                        <div className="min-w-0 flex-1">
                            <button
                                type="button"
                                onClick={() => onSelect(host)}
                                id={compact ? "inspect-host-" + host.id : undefined}
                                aria-label={`Inspect ${resourceLabel(host.name)}`}
                                className="group arrow-link block min-h-7 max-w-full rounded text-left text-lg font-semibold tracking-tight text-pretty wrap-anywhere hover:text-accent-300 focus-visible:outline-2 focus-visible:outline-accent-300 @min-[14rem]/host:text-xl"
                            >
                                {resourceLabel(host.name)}
                                <OpenArrow className="text-primary-400 group-hover:text-accent-300 group-focus-visible:text-accent-300" />
                            </button>
                            <p className="text-xs text-primary-400">
                                {host.kind === "node" ? "Proxmox node" : "Physical host"}
                            </p>
                        </div>
                        <div className="flex h-11 shrink-0 items-center">
                            <ResourceStatus state={stale ? "unknown" : host.state} />
                        </div>
                    </div>
                    <div className={compact ? "mt-3" : "mt-5"}>
                        <HostReadings
                            host={host}
                            filesystems={filesystems}
                            stale={stale}
                        />
                    </div>
                </li>
            ))}
        </ul>
    );
}
