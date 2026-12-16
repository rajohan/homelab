import { Badge, EmptyState, SectionHeader } from "@homelab/ui";
import { Monitor, MonitorOff } from "lucide-react";

import type { api } from "../../api/client";
import { olderComputerVersion } from "../mira/computerVersions";
import { computerName } from "../mira/useComputers";
import { WindowsDownload } from "./WindowsDownload";

type Overview = Awaited<ReturnType<typeof api.releases.overview.query>>;

/**
 * Show the operator's installed Windows companions beside verified release downloads.
 * @param props - Authorized release overview, current download deadline and passive refresh callback.
 * @returns Version and connection status without pairing or remote installation controls.
 */
export function WindowsRelease({
    data,
    expiresAt,
    refresh,
}: {
    readonly data: Overview;
    readonly expiresAt: number | null;
    readonly refresh: () => void;
}) {
    const release = data.release;
    const download = expiresAt && release?.value.verified ? release.value.computer : null;
    const computers = data.computers.filter((computer) => computer.platform === "win32");
    return (
        <section className="@container/windows space-y-3 rounded-xl border border-primary-700 bg-surface-card p-4 text-sm">
            <SectionHeader
                title="Homelab for Windows"
                icon={Monitor}
                actions={
                    download &&
                    expiresAt && (
                        <WindowsDownload
                            url={download.url}
                            expiresAt={expiresAt}
                            refresh={refresh}
                        />
                    )
                }
            />
            <p className="text-primary-400">
                {download
                    ? `Version ${download.version} · Windows 10 or later · x64`
                    : "Refresh release to check the latest Windows download."}
            </p>
            {computers.length === 0 ? (
                <EmptyState message="No Windows computers paired yet." />
            ) : (
                <dl className="grid grid-cols-1 gap-2 @min-[46rem]/windows:grid-cols-2">
                    {computers.map((computer) => {
                        const Icon = computer.connected ? Monitor : MonitorOff;
                        const needsUpdate =
                            download &&
                            olderComputerVersion(
                                computer.companionVersion,
                                download.version
                            );
                        return (
                            <div
                                key={computer.id}
                                className="grid min-w-0 grid-cols-[auto_minmax(0,1fr)] items-start gap-x-2.5 gap-y-1.5 rounded-lg border border-primary-700 bg-white/[0.035] p-3"
                            >
                                <dt className="col-span-2 grid grid-cols-subgrid items-start font-medium wrap-anywhere">
                                    <Icon
                                        size={17}
                                        className={
                                            computer.connected
                                                ? "mt-0.5 text-accent-300"
                                                : "mt-0.5 text-primary-400"
                                        }
                                        aria-hidden="true"
                                    />
                                    <span>{computerName(computer, data.computers)}</span>
                                </dt>
                                <dd className="col-start-2 flex min-w-0 flex-wrap items-center gap-2 text-xs wrap-anywhere text-primary-300 tabular-nums">
                                    <span>
                                        {computer.companionVersion ?? "Unknown version"}
                                    </span>
                                    {!computer.connected && <Badge>Offline</Badge>}
                                    {needsUpdate && (
                                        <Badge tone="warning">Update available</Badge>
                                    )}
                                </dd>
                            </div>
                        );
                    })}
                </dl>
            )}
        </section>
    );
}
