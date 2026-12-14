import type { MiraComputerSummary } from "@homelab/contracts/miraComputers";
import {
    Badge,
    Button,
    Card,
    ConfirmDialog,
    EmptyState,
    ErrorNotice,
    LoadingState,
    RefreshButton,
    SectionHeader,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Monitor, Plus, Unplug } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useExpired } from "../operations/useExpired";
import { useOperation } from "../operations/useOperation";
import { WindowsDownload } from "../releases/WindowsDownload";
import { ComputerPairDialog } from "./ComputerPairDialog";
import { olderComputerVersion } from "./computerVersions";
import { DesktopComputer } from "./DesktopComputer";
import { computerName, useComputers } from "./useComputers";

/**
 * Manage the signed-in operator's paired computers using the existing Settings card design.
 * @returns Bounded inventory, one-use pairing and confirmed versioned revocation.
 */
export function MiraComputers() {
    const [pairing, setPairing] = useState(false);
    const [selected, setSelected] = useState<MiraComputerSummary>();
    const { query, fresh } = useComputers(15_000);
    const computers = query.data ?? [];
    const release = useQuery({
        queryKey: ["operations", "mira", "computer-download"],
        queryFn: ({ signal }) => api.mira.computers.download.query(undefined, { signal }),
        refetchInterval: 60_000,
        retry: false,
    });
    const expiresAt = Date.parse(release.data?.expiresAt ?? "");
    const expired = useExpired(expiresAt);
    const download = !release.isError && !expired ? release.data?.download : null;
    const revoke = useOperation((computer: MiraComputerSummary, signal) =>
        api.mira.computers.revoke.mutate(
            { id: computer.id, version: computer.version },
            { signal }
        )
    );
    return (
        <Card className="@container/computers space-y-4">
            <div className="grid gap-3 @min-[48rem]/computers:grid-cols-[minmax(0,1fr)_auto] @min-[48rem]/computers:items-center">
                <SectionHeader title="Computers" icon={Monitor} />
                <div
                    className={`grid gap-2 ${download ? "@min-[48rem]/computers:grid-cols-2" : ""}`}
                >
                    {download && (
                        <WindowsDownload
                            url={download.url}
                            expiresAt={expiresAt}
                            refresh={() => void release.refetch()}
                        />
                    )}
                    <Button size="sm" fullWidth onClick={() => setPairing(true)}>
                        <Plus size={16} aria-hidden="true" />
                        Pair computer
                    </Button>
                </div>
            </div>
            <DesktopComputer />
            {release.isPending && <LoadingState label="Checking Windows download…" />}
            {release.error && <ErrorNotice error={release.error} />}
            {release.isSuccess && (
                <p className="text-sm text-primary-400">
                    {download
                        ? `Windows 10 or later · x64 · Version ${download.version}`
                        : "Windows download unavailable. Refresh Releases to check for a verified installer."}
                </p>
            )}
            {query.isPending && <LoadingState label="Loading computers…" />}
            {query.error && (
                <div className="space-y-3">
                    <ErrorNotice error={query.error} />
                    <RefreshButton
                        pending={query.isFetching}
                        onClick={() => void query.refetch()}
                    >
                        Try again
                    </RefreshButton>
                </div>
            )}
            {fresh && computers.length === 0 && (
                <EmptyState message="No computers paired yet." />
            )}
            {computers.length > 0 && (
                <div className="divide-y divide-primary-700 rounded-lg border border-primary-700 bg-surface-card">
                    {computers.map((computer) => {
                        const status = fresh
                            ? computerStatus(computer, query.dataUpdatedAt)
                            : "Status unavailable";
                        return (
                            <section
                                key={computer.id}
                                className="@container/computer p-4"
                            >
                                <div className="grid gap-3 @min-[32rem]/computer:grid-cols-[minmax(0,1fr)_auto] @min-[32rem]/computer:items-center">
                                    <SectionHeader
                                        title={computerName(computer, computers)}
                                        icon={Monitor}
                                        badge={
                                            <div className="flex flex-wrap gap-2">
                                                <Badge tone={computerStatusTone(status)}>
                                                    {status}
                                                </Badge>
                                                {fresh &&
                                                    download &&
                                                    computer.state === "paired" &&
                                                    Date.parse(computer.expiresAt) >
                                                        query.dataUpdatedAt &&
                                                    computer.platform === "win32" &&
                                                    olderComputerVersion(
                                                        computer.companionVersion,
                                                        download.version
                                                    ) && (
                                                        <Badge tone="warning">
                                                            Update available
                                                        </Badge>
                                                    )}
                                            </div>
                                        }
                                        description={
                                            computer.platform
                                                ? `${platformLabel(computer.platform)} · ${computer.companionVersion ?? "Unknown version"}`
                                                : "Complete pairing in the companion app."
                                        }
                                    />
                                    <Button
                                        variant="secondary"
                                        className="w-full @min-[32rem]/computer:w-auto"
                                        onClick={() =>
                                            setSelected({
                                                ...computer,
                                                label: computerName(computer, computers),
                                            })
                                        }
                                    >
                                        <Unplug size={16} aria-hidden="true" />
                                        {computer.state === "pending"
                                            ? "Cancel pairing"
                                            : "Revoke"}
                                    </Button>
                                </div>
                            </section>
                        );
                    })}
                </div>
            )}
            {pairing && <ComputerPairDialog onClose={() => setPairing(false)} />}
            {selected && (
                <ConfirmDialog
                    title={
                        selected.state === "pending"
                            ? "Cancel this pairing?"
                            : "Revoke this computer?"
                    }
                    description={`${selected.label} will no longer be able to connect with this pairing.`}
                    confirmLabel={
                        selected.state === "pending"
                            ? "Cancel pairing"
                            : "Revoke computer"
                    }
                    onClose={() => setSelected(undefined)}
                    onConfirm={async () => {
                        await revoke.mutateAsync(selected);
                        setSelected(undefined);
                    }}
                />
            )}
        </Card>
    );
}

function computerStatus(computer: MiraComputerSummary, checkedAt: number): string {
    if (Date.parse(computer.expiresAt) <= checkedAt) return "Pairing expired";
    if (computer.state === "pending") return "Waiting for pairing";
    return computer.connected ? "Connected" : "Disconnected";
}
function platformLabel(platform: string): string {
    if (platform === "win32") return "Windows";
    return platform === "darwin" ? "macOS" : "Linux";
}

function computerStatusTone(status: string) {
    if (status === "Connected") return "positive";
    return status === "Waiting for pairing" ? "info" : "warning";
}
