import type {
    FilesystemMetric,
    InfrastructureHost,
} from "@homelab/contracts/infrastructure";
import { formatMetric, OpenArrow, SectionIcon } from "@homelab/ui";
import { Cpu, Server } from "lucide-react";
import type { ReactNode } from "react";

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
    history,
}: {
    readonly filesystems: readonly FilesystemMetric[];
    readonly hosts: readonly InfrastructureHost[];
    readonly stale: boolean;
    readonly history: (host: InfrastructureHost, index: number) => ReactNode;
    readonly onSelect: (host: InfrastructureHost) => void;
}) {
    return (
        <ul aria-label="Physical host readings" className="physical-hosts">
            {hosts.map((host, index) => (
                <li key={host.id}>
                    <div className="@container/host flex min-w-0 items-start gap-2.5">
                        <SectionIcon
                            icon={host.kind === "node" ? Server : Cpu}
                            className="h-7"
                        />
                        <div className="min-w-0 flex-1">
                            <button
                                type="button"
                                id={"inspect-host-" + host.id}
                                onClick={() => onSelect(host)}
                                aria-label={`Inspect ${resourceLabel(host.name)}`}
                                className="group arrow-link block min-h-7 max-w-full rounded text-left text-lg font-semibold tracking-tight text-pretty wrap-anywhere hover:text-accent-300 focus-visible:outline-2 focus-visible:outline-accent-300 @min-[14rem]/host:text-xl"
                            >
                                {resourceLabel(host.name)}
                                <OpenArrow className="text-primary-400 group-hover:text-accent-300 group-focus-visible:text-accent-300" />
                            </button>
                            <p className="flex flex-wrap gap-x-1.5 text-xs leading-5 text-primary-400">
                                <span>
                                    {host.kind === "node"
                                        ? "Proxmox node"
                                        : "Physical host"}
                                </span>
                                {!stale && host.uptime !== null && (
                                    <span className="whitespace-nowrap">
                                        <span aria-hidden="true" className="me-1.5">
                                            ·
                                        </span>
                                        Up {formatMetric(host.uptime, "seconds")}
                                    </span>
                                )}
                            </p>
                        </div>
                        <div className="flex min-h-7 shrink-0 items-center">
                            <ResourceStatus state={stale ? "unknown" : host.state} />
                        </div>
                    </div>
                    <div className="min-w-0">
                        <HostReadings
                            host={host}
                            filesystems={filesystems}
                            stale={stale}
                        />
                    </div>
                    {history(host, index)}
                </li>
            ))}
        </ul>
    );
}
