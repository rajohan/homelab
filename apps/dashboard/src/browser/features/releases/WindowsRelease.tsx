import { Badge, EmptyState, SectionHeader } from "@homelab/ui";
import { Monitor } from "lucide-react";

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
        <section className="space-y-3 rounded-lg border border-primary-700 bg-surface-card p-4 text-sm">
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
                <dl className="divide-y divide-primary-700 rounded-lg border border-primary-700 bg-surface-card">
                    {computers.map((computer) => (
                        <div
                            key={computer.id}
                            className="flex flex-wrap items-center justify-between gap-2 p-3"
                        >
                            <dt className="min-w-0 wrap-anywhere">
                                {computerName(computer, data.computers)}
                            </dt>
                            <dd className="flex flex-wrap items-center gap-2">
                                <span>
                                    {computer.companionVersion ?? "Unknown version"}
                                </span>
                                {!computer.connected && <Badge>Offline</Badge>}
                                {download &&
                                    olderComputerVersion(
                                        computer.companionVersion,
                                        download.version
                                    ) && <Badge tone="warning">Update available</Badge>}
                            </dd>
                        </div>
                    ))}
                </dl>
            )}
        </section>
    );
}
