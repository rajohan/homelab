import type { MiraComputerSummary } from "@homelab/contracts/miraComputers";
import {
    ActionGroup,
    Badge,
    Button,
    ConfirmDialog,
    EmptyState,
    IconButton,
    InventoryToolbar,
    QueryStatus,
    Timestamp,
    useClock,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { KeyRound, Monitor, Plus, Unplug } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import { api } from "../../api/client";
import { useExpired } from "../operations/useExpired";
import { useOperation } from "../operations/useOperation";
import { WindowsDownload } from "../releases/WindowsDownload";
import { ComputerPairDialog } from "./ComputerPairDialog";
import { olderComputerVersion } from "./computerVersions";
import { DesktopComputer } from "./DesktopComputer";
import { EditorSync } from "./EditorSync";
import type { SshOffer } from "./sshAccess";
import { SshAccessDialog } from "./SshAccessDialog";
import { computerName, useComputers } from "./useComputers";
import { WindowsSetup } from "./WindowsSetup";

const platforms = { win32: "Windows", darwin: "macOS", linux: "Linux" };

/** Keep pairing, Windows controls and the operator's connected devices on one scroll surface.
 * @returns Device activity and versioned removal actions, with a verified download while it is fresh.
 */
export function MiraComputers() {
    const toolbar = useRef<HTMLDivElement>(null);
    useLayoutEffect(() => {
        const url = new URL(globalThis.location.href);
        if (url.hash !== "#connections" || url.searchParams.get("focus") !== "computers")
            return;
        const node = toolbar.current;
        const section = node?.closest<HTMLElement>('[data-ui="section-body"]');
        if (!section || !node) return;
        // Consume the tray request once. Returning to this section keeps the
        // reading position, while a later tray click asks for Computers again.
        url.searchParams.delete("focus");
        globalThis.history.replaceState(globalThis.history.state, "", url);
        section.scrollTop +=
            node.getBoundingClientRect().top -
            section.getBoundingClientRect().top -
            section.clientTop;
    }, []);
    const [pairing, setPairing] = useState(false);
    const [access, setAccess] = useState<SshOffer | "manage">();
    const [selected, setSelected] = useState<MiraComputerSummary>();
    const { query, fresh } = useComputers(15_000);
    const computers = query.data ?? [];
    const checkedAt = Math.max(query.dataUpdatedAt, useClock("minute").getTime());
    const release = useQuery({
        queryKey: ["operations", "mira", "computer-download"],
        queryFn: ({ signal }) => api.mira.computers.download.query(undefined, { signal }),
        refetchInterval: 60_000,
        retry: false,
    });
    const expiresAt = Date.parse(release.data?.expiresAt ?? "");
    const expired = useExpired(expiresAt);
    const download = !release.isError && !expired ? release.data?.download : null;
    const manageKeys = (
        <Button
            icon={KeyRound}
            size="sm"
            variant="secondary"
            onClick={() => setAccess("manage")}
        >
            SSH access
        </Button>
    );
    const revoke = useOperation((computer: MiraComputerSummary, signal) =>
        api.mira.computers.revoke.mutate(
            { id: computer.id, version: computer.version },
            { signal }
        )
    );
    const changed =
        !!selected &&
        !computers.some(
            (pc) =>
                pc.id === selected.id &&
                pc.version === selected.version &&
                pc.state === selected.state
        );
    return (
        <>
            <InventoryToolbar
                ref={toolbar}
                title="Computers"
                icon={Monitor}
                actions={
                    download ? (
                        <ActionGroup>
                            <WindowsDownload
                                url={download.url}
                                expiresAt={expiresAt}
                                refresh={() => void release.refetch()}
                            />
                            {manageKeys}
                        </ActionGroup>
                    ) : (
                        manageKeys
                    )
                }
                primary={
                    <Button
                        icon={Plus}
                        size="sm"
                        aria-label="Pair computer"
                        onClick={() => setPairing(true)}
                    >
                        <span>
                            Pair
                            <span className="@max-[22rem]/inventory-tools:hidden">
                                {" "}
                                computer
                            </span>
                        </span>
                    </Button>
                }
            >
                <QueryStatus
                    query={release}
                    label="Checking Windows download…"
                    source="Windows download"
                />
                {release.isSuccess && (
                    <p className="text-xs leading-5 wrap-anywhere text-primary-400 @min-[47rem]/inventory-tools:-mt-2 @min-[47rem]/inventory-tools:ps-8">
                        {download
                            ? `Windows 10 or later · x64 · Version ${download.version}`
                            : "Windows download unavailable. Refresh Releases to check for a verified installer."}
                    </p>
                )}
            </InventoryToolbar>
            <div className="space-y-3 bg-surface-panel p-4 sm:p-5">
                <DesktopComputer />
                <WindowsSetup computers={computers} fresh={fresh} onReview={setAccess} />
                {access && (
                    <SshAccessDialog
                        computers={computers}
                        fresh={fresh}
                        offer={access === "manage" ? null : access}
                        onClose={() => setAccess(undefined)}
                    />
                )}
                <EditorSync computers={computers} fresh={fresh} />
                <QueryStatus
                    query={query}
                    label="Loading computers…"
                    source="Computers"
                />
                {fresh && computers.length === 0 && (
                    <EmptyState icon={Monitor} message="No computers paired yet." />
                )}
                {computers.length > 0 && (
                    <ul
                        aria-label="Paired computers"
                        className="grid min-w-0 grid-cols-[repeat(auto-fit,minmax(min(100%,18rem),1fr))] gap-3"
                    >
                        {computers.map((computer) => {
                            const name = computerName(computer, computers);
                            const pending = computer.state === "pending";
                            const ended = Date.parse(computer.expiresAt) <= checkedAt;
                            const state = computerState(computer, fresh, ended);
                            const pairingHint = ended
                                ? "Pairing window closed."
                                : "Complete pairing in the companion app.";
                            const update =
                                fresh &&
                                download &&
                                !pending &&
                                !ended &&
                                computer.platform === "win32" &&
                                olderComputerVersion(
                                    computer.companionVersion,
                                    download.version
                                );
                            return (
                                <li
                                    key={computer.id}
                                    className="grid min-w-0 grid-cols-[1.25rem_minmax(0,1fr)_auto] content-start items-start gap-x-2.5 gap-y-1.5 rounded-xl border border-primary-700 bg-surface-card p-3"
                                >
                                    <Monitor
                                        size={18}
                                        className="mt-0.5 w-5 shrink-0 text-primary-400"
                                        aria-hidden="true"
                                    />
                                    <div className="min-w-0 space-y-1 wrap-anywhere">
                                        <h3 className="text-sm font-semibold">{name}</h3>
                                        <p className="text-xs text-primary-300">
                                            {computer.platform
                                                ? `${platforms[computer.platform]} · ${computer.companionVersion ?? "Unknown version"}`
                                                : pairingHint}
                                        </p>
                                    </div>
                                    <IconButton
                                        icon={Unplug}
                                        variant="danger"
                                        label={
                                            pending
                                                ? `Cancel pairing for ${name}`
                                                : `Revoke ${name}`
                                        }
                                        disabled={!fresh}
                                        onClick={() =>
                                            setSelected({ ...computer, label: name })
                                        }
                                    />
                                    <div className="col-span-2 col-start-2 flex min-w-0 flex-wrap items-center gap-1.5">
                                        <Badge tone={state.tone}>{state.label}</Badge>
                                        {update && (
                                            <Badge tone="warning">Update available</Badge>
                                        )}
                                    </div>
                                    <div className="col-span-full mt-1 space-y-1 border-t border-white/10 pt-2 text-xs text-primary-400">
                                        {!pending && (
                                            <p>
                                                {computer.lastSeenAt ? (
                                                    <>
                                                        Last seen{" "}
                                                        <Timestamp
                                                            value={computer.lastSeenAt}
                                                        />
                                                    </>
                                                ) : (
                                                    "Not seen yet"
                                                )}
                                            </p>
                                        )}
                                        <p>
                                            {ended ? "Expired" : "Expires"}{" "}
                                            <Timestamp value={computer.expiresAt} />
                                        </p>
                                    </div>
                                </li>
                            );
                        })}
                    </ul>
                )}
            </div>
            {pairing && <ComputerPairDialog onClose={() => setPairing(false)} />}
            {selected && (
                <ConfirmDialog
                    title={
                        selected.state === "pending"
                            ? "Cancel this pairing?"
                            : "Revoke this computer?"
                    }
                    description={
                        changed
                            ? "The pairing changed. Close this dialog and check the current computer."
                            : `${selected.label} will no longer be able to connect with this pairing.${selected.platform === "win32" ? " SSH keys are separate. Use SSH access to revoke them." : ""}`
                    }
                    confirmDisabled={changed || !fresh}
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
        </>
    );
}
function computerState(computer: MiraComputerSummary, fresh: boolean, expired: boolean) {
    if (!fresh) return { label: "Stale", tone: "warning" } as const;
    if (expired) return { label: "Pairing expired", tone: "warning" } as const;
    if (computer.state === "pending")
        return { label: "Waiting for pairing", tone: "info" } as const;
    return computer.connected
        ? ({ label: "Connected", tone: "positive" } as const)
        : ({ label: "Disconnected", tone: "warning" } as const);
}
