import type {
    EditorChange,
    EditorStatus,
    MiraComputerSummary,
} from "@homelab/contracts/miraComputers";
import {
    Badge,
    Button,
    ErrorNotice,
    FeedDisclosure,
    Notice,
    SectionHeader,
    Switch,
    Timestamp,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { CodeXml, History, Settings2 } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { hasDesktopBridge, requestDesktop } from "./desktopClient";
import { EditorChangeDialog } from "./EditorChangeDialog";
import { EditorExtensions } from "./EditorExtensions";
import { computerName } from "./useComputers";
import { useDesktopState } from "./useDesktopState";

const states = {
    off: ["Off", "neutral"],
    offline: ["Offline", "warning"],
    missing: ["VS Code missing", "warning"],
    unreadable: ["Check profile", "danger"],
    waiting: ["Waiting", "info"],
    queued: ["Syncing", "info"],
    failed: ["Retrying", "warning"],
    synced: ["Synced", "positive"],
} as const;
const restoreStates = {
    pending: ["Waiting for Windows…", "neutral"],
    running: ["Restoring settings and missing extensions…", "neutral"],
    restored: ["Profile restored. You can now use this PC as the source.", "positive"],
    missing: ["Install VS Code before restoring the profile.", "warning"],
    expired: ["The restore request expired. Check this PC and try again.", "warning"],
    partial: [
        "Settings restored. Some extension versions could not be installed.",
        "warning",
    ],
    failed: [
        "Could not restore the profile. Check your VS Code files and try again.",
        "danger",
    ],
} as const;

/** Show a single source for code-server. Only the connected Windows PC may opt in or restore.
 * @param props - The current operator's computer inventory and its freshness.
 * @returns Portable editor controls when the operator owns code-server.
 */
export function EditorSync({
    computers,
    fresh,
}: {
    computers: readonly MiraComputerSummary[];
    fresh: boolean;
}) {
    const desktop = useDesktopState();
    const [confirm, setConfirm] = useState<EditorChange>();
    const sync = useQuery({
        queryKey: ["operations", "mira", "editor-sync"],
        queryFn: ({ signal }) => api.mira.computers.editor.query(undefined, { signal }),
        refetchInterval: (q) =>
            ["pending", "running"].includes(q.state.data?.restoreState ?? "")
                ? 3000
                : 15_000,
        retry: false,
    });
    const change = useOperation(
        async (input: EditorChange, signal) => {
            const grant = await api.mira.computers.syncEditor.mutate(input, { signal });
            if (input.action === "enable" || input.action === "restore") {
                try {
                    if (!grant) throw new Error("The editor request was not confirmed.");
                    await requestDesktop(
                        {
                            action: "editorSync",
                            computer: input.computer,
                            grant,
                            restore: input.action === "restore",
                        },
                        signal
                    );
                } catch (error) {
                    // The server may have accepted the change before local delivery failed.
                    await sync.refetch();
                    throw error;
                }
            }
        },
        () => setConfirm(undefined)
    );
    const status = sync.data;
    if (sync.isError) return <ErrorNotice error={sync.error} source="Editor sync" />;
    if (!status || (!hasDesktopBridge() && !status.computer && !status.capturedAt))
        return null;
    const pc =
        desktop.isSuccess && hasDesktopBridge() && fresh
            ? computers.find(
                  (c) =>
                      c.id === desktop.data.computerId &&
                      c.connected &&
                      c.sharingCompatible
              )
            : undefined;
    const source = computers.find((c) => c.id === status.computer);
    const active = !!status.computer;
    const restoring =
        status.restoreState === "pending" || status.restoreState === "running";
    const restore =
        status.restoreTarget && status.restoreTarget === pc?.id && status.restoreState
            ? restoreStates[status.restoreState]
            : null;
    const actionsDisabled = change.isPending || !fresh || restoring;
    const canStart = !active && pc;
    const [label, tone] = summary(status);
    const revision = status.revision;
    return (
        <section className="@container/editor space-y-3 rounded-lg border border-primary-700 bg-surface-card p-4">
            <SectionHeader
                title="VS Code"
                icon={CodeXml}
                badge={<Badge tone={tone}>{label}</Badge>}
                description={
                    source
                        ? `${computerName(source, computers)} → code-server`
                        : undefined
                }
                compactActions
                actions={
                    canStart && revision && status.capturedAt ? (
                        <Button
                            size="sm"
                            variant="secondary"
                            icon={History}
                            disabled={actionsDisabled}
                            onClick={() =>
                                setConfirm({
                                    action: "restore",
                                    computer: pc.id,
                                    revision,
                                })
                            }
                        >
                            Restore profile
                        </Button>
                    ) : null
                }
            />
            {active || pc ? (
                <Switch
                    className={active ? "items-center" : "items-start"}
                    label="Sync to code-server"
                    checked={active}
                    disabled={actionsDisabled}
                    description={
                        active
                            ? undefined
                            : "Use portable settings and approved extensions from this PC."
                    }
                    onChange={(enabled) => {
                        if (enabled && pc)
                            setConfirm({ action: "enable", computer: pc.id, revision });
                        if (!enabled && revision)
                            setConfirm({ action: "disable", revision });
                    }}
                />
            ) : (
                <p className="text-sm text-primary-400">
                    Connect this PC in the current Windows app to sync or restore VS Code.
                </p>
            )}
            {restore && <Notice tone={restore[1]}>{restore[0]}</Notice>}
            {status.state === "unreadable" && (
                <Notice tone="warning">
                    Check the default VS Code settings and extension list. Nothing was
                    replaced.
                </Notice>
            )}
            {status.state === "failed" && (
                <Notice tone="warning">
                    Main did not confirm the import. Check Worker activity.
                </Notice>
            )}
            {active && status.pendingRemovals.length > 0 && (
                <Notice tone="warning">
                    <span className="wrap-anywhere">
                        Removal pending on Main · {status.pendingRemovals.join(", ")}
                    </span>
                </Notice>
            )}
            {status.capturedAt && (
                <>
                    <div className="min-w-0 divide-y divide-primary-700 overflow-hidden rounded-lg border border-primary-700 [&>details]:bg-white/5">
                        <FeedDisclosure
                            title="Portable settings"
                            icon={<Settings2 />}
                            status={<Badge>{status.settings.length}</Badge>}
                        >
                            <ul className="grid gap-1.5 text-sm wrap-anywhere text-primary-300 @min-[34rem]/editor:grid-cols-2">
                                {status.settings.map((k) => (
                                    <li key={k}>{k}</li>
                                ))}
                            </ul>
                        </FeedDisclosure>
                        <EditorExtensions
                            status={status}
                            disabled={actionsDisabled || !!confirm}
                            onChange={setConfirm}
                        />
                    </div>
                    <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-primary-400">
                        {active && status.appliedAt ? "Last sync" : "Saved profile"}
                        <Timestamp
                            value={
                                active && status.appliedAt
                                    ? status.appliedAt
                                    : status.capturedAt
                            }
                        />
                    </div>
                </>
            )}
            {confirm && (
                <EditorChangeDialog
                    status={status}
                    change={confirm}
                    disabled={
                        !fresh ||
                        confirm.revision !== revision ||
                        ("computer" in confirm && confirm.computer !== pc?.id)
                    }
                    onClose={() => setConfirm(undefined)}
                    onConfirm={async () => {
                        await change.mutateAsync(confirm);
                    }}
                />
            )}
        </section>
    );
}

function summary(status: EditorStatus) {
    if (status.state === "synced") {
        if (status.extensions.some((ext) => ext.allowed === null))
            return ["Needs review", "warning"] as const;
        if (status.extensions.some((ext) => ext.state === "waiting"))
            return states.queued;
        if (
            status.pendingRemovals.length > 0 ||
            status.extensions.some(
                (ext) =>
                    ext.allowed && ext.state !== "installed" && ext.state !== "managed"
            )
        )
            return ["Incomplete", "warning"] as const;
    }
    return states[status.state];
}
