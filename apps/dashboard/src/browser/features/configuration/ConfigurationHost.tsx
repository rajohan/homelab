import { Badge, Button, HeadingLabel, Timestamp } from "@homelab/ui";
import {
    ChevronRight,
    FileCheck,
    FilePen,
    FileQuestion,
    History,
    RotateCw,
    Server,
    ShieldAlert,
    ShieldCheck,
    TriangleAlert,
    Undo2,
    UserX,
} from "lucide-react";
import { useId, useState } from "react";

import type { ConfigurationChange } from "./configurationChange";
import { ConfigurationItems } from "./ConfigurationItems";
import type { HostConfiguration } from "./configurationQuery";
import { configurationIssues } from "./configurationStatus";

/**
 * Show how one host differs from its installed release and what an operator can do about it.
 * @param props - The host's stored report, whether actions are available and the confirmation callback.
 * @returns A named host section with its statuses, the entries behind them and their actions.
 */
export function ConfigurationHost({
    host,
    disabled,
    onChange,
}: {
    readonly host: HostConfiguration;
    readonly disabled: boolean;
    readonly onChange: (change: ConfigurationChange) => void;
}) {
    const heading = useId();
    const report = host.report;
    const outdated = report
        ? [...report.changed, ...report.removed, ...report.notEnabled]
        : [];
    const locked = disabled || !host.current || !report?.catalog;
    const historical = Boolean(report && !host.current);
    const change = (action: ConfigurationChange["action"]) => (item?: string) =>
        onChange({
            source: host.source,
            checkedAt: host.checkedAt,
            catalogMatch: host.catalogMatch,
            ...(action === "apply" && report
                ? {
                      changes: [
                          ...report.changed.map((path) => `Write · ${path}`),
                          ...report.removed.map((path) => `Remove · ${path}`),
                          ...report.notEnabled.map((unit) => `Enable · ${unit}`),
                      ],
                  }
                : {}),
            host: host.label,
            action,
            ...(item === undefined ? {} : { item }),
            ...(action === "restart" &&
            item !== undefined &&
            host.proxmoxRestarts.includes(item)
                ? { proxmox: true }
                : {}),
        });
    const issues = configurationIssues(host);
    const clear = report && issues.length === 0;
    // A guarded file that is in place but has an earlier copy can still be put back.
    const restorable =
        report?.restorable.filter((path) => !report.guarded.includes(path)) ?? [];
    // Every host starts closed: the statuses beside its name say whether it needs opening.
    const [open, setOpen] = useState(false);
    const details = historical || Boolean(host.error) || Boolean(report);
    return (
        <section aria-labelledby={heading} className="@container/configuration min-w-0">
            <header className="flex min-h-13 flex-wrap items-center gap-x-3 gap-y-2 bg-surface-heading px-3 py-2 sm:px-4">
                {/* The statuses follow the name and wrap under it when the row is full. */}
                <div className="flex min-w-0 flex-[1_1_16rem] flex-wrap items-center gap-x-3 gap-y-1.5">
                    <h3 id={heading} className="min-w-0 font-semibold">
                        {details ? (
                            <button
                                type="button"
                                aria-expanded={open}
                                aria-controls={open ? `${heading}-details` : undefined}
                                onClick={() => setOpen(!open)}
                                className="flex min-h-9 cursor-pointer items-center gap-2 rounded text-left hover:text-accent-300 focus-visible:outline-2 focus-visible:outline-accent-300"
                            >
                                <ChevronRight
                                    size={16}
                                    aria-hidden="true"
                                    className={`shrink-0 text-primary-400 transition-transform motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
                                />
                                <HeadingLabel icon={Server}>{host.label}</HeadingLabel>
                            </button>
                        ) : (
                            <span className="flex min-h-9 items-center gap-2 pl-6">
                                <HeadingLabel icon={Server}>{host.label}</HeadingLabel>
                            </span>
                        )}
                    </h3>
                    <div className="flex flex-wrap items-center gap-1.5">
                        {host.error && <Badge tone="danger">Check failed</Badge>}
                        {!report && !host.error && <Badge>Not checked</Badge>}
                        {historical && !host.error && (
                            <Badge tone="warning">Check required</Badge>
                        )}
                        {host.current &&
                            issues.map((issue) => (
                                <Badge key={issue} tone="warning">
                                    {issue}
                                </Badge>
                            ))}
                        {clear && host.current && (
                            <Badge tone="positive">Up to date</Badge>
                        )}
                    </div>
                </div>
                {outdated.length > 0 && (
                    <Button
                        className="w-full @min-[30rem]/configuration:ml-auto @min-[30rem]/configuration:w-auto"
                        icon={FileCheck}
                        size="sm"
                        disabled={locked || report?.applyPending === null}
                        aria-label={`Apply configuration on ${host.label}`}
                        onClick={() => change("apply")()}
                    >
                        Apply
                    </Button>
                )}
            </header>
            {details && open && (
                <div
                    id={`${heading}-details`}
                    className="divide-y divide-primary-700/70 border-t border-primary-700/70 bg-primary-800/65 p-3 sm:px-4"
                >
                    {(host.error || historical) && (
                        <p className="flex items-start gap-2 py-3 text-sm wrap-anywhere text-primary-200 first:pt-0 last:pb-0">
                            <TriangleAlert
                                size={16}
                                aria-hidden="true"
                                className="mt-0.5 shrink-0 text-amber-300"
                            />
                            <span>
                                {host.error ?? "Configuration is unverified."}
                                {host.reportedAt && (
                                    <>
                                        {" "}
                                        Last report from{" "}
                                        <Timestamp value={host.reportedAt} />.
                                    </>
                                )}{" "}
                                Run Check before making changes.
                            </span>
                        </p>
                    )}
                    {report && (
                        <>
                            <div className="grid gap-2 py-3 text-sm wrap-anywhere text-primary-300 first:pt-0 @sm/configuration:grid-cols-2">
                                <span>Target release · {host.desiredVersion}</span>
                                <span>Host tool · {report.toolVersion ?? "Unknown"}</span>
                                <span>
                                    Managed files · {report.managedFiles ?? "Unknown"}
                                </span>
                                {host.reportedAt && (
                                    <span>
                                        Reported · <Timestamp value={host.reportedAt} />
                                    </span>
                                )}
                                {(!report.catalog || report.applyPending === null) && (
                                    <p className="col-span-full">
                                        Update the host tool and check again before
                                        applying changes.
                                    </p>
                                )}
                                {report.applyPending && (
                                    <p className="col-span-full">
                                        The last apply has not finished. Check again after
                                        the next 15-minute retry. If it stays pending,
                                        inspect homelab-host-files.service.
                                    </p>
                                )}
                                {report.catalog && host.catalogMatch !== true && (
                                    <p className="col-span-full">
                                        Apply uses the files in the installed host tool.
                                        Update the tool first to use the target release.
                                    </p>
                                )}
                            </div>
                            <ConfigurationItems
                                title="Configuration outdated"
                                icon={FilePen}
                                note="Apply writes files, removes retired files and starts newly enabled units."
                                items={outdated}
                                disabled={locked}
                            />
                            <ConfigurationItems
                                title="Configuration missing"
                                icon={FileQuestion}
                                note="The last report could not find these files on the host."
                                items={report.missing}
                                disabled={locked}
                            />
                            <ConfigurationItems
                                title="Manual approval required"
                                icon={ShieldAlert}
                                note="Firewall, SSH, sudo and database access files are installed one at a time."
                                items={report.guarded}
                                disabled={locked}
                                actions={[
                                    {
                                        label: "Approve and install",
                                        icon: ShieldCheck,
                                        onSelect: change("applyGuarded"),
                                    },
                                    {
                                        label: "Restore previous",
                                        icon: Undo2,
                                        available: (path) =>
                                            report.restorable.includes(path),
                                        onSelect: change("restore"),
                                    },
                                ]}
                            />
                            <ConfigurationItems
                                title="Service restart required"
                                icon={RotateCw}
                                note={
                                    host.proxmoxRestarts.length > 0
                                        ? "These units still use earlier files. Proxmox waits for running jobs before restarting worker dependencies. Only the dashboard worker can restart automatically after the scheduled check."
                                        : "These units still run with the files of an earlier release."
                                }
                                items={report.restartRequired}
                                disabled={locked}
                                actions={[
                                    {
                                        label: "Restart",
                                        icon: RotateCw,
                                        onSelect: change("restart"),
                                    },
                                ]}
                            />
                            <ConfigurationItems
                                title="Retired accounts"
                                icon={UserX}
                                note="No release uses these accounts any more."
                                items={report.retiredAccounts}
                                disabled={locked}
                                actions={[
                                    {
                                        label: "Remove account",
                                        icon: UserX,
                                        onSelect: change("retireAccount"),
                                    },
                                ]}
                            />
                            <ConfigurationItems
                                title="Installed guarded files"
                                icon={History}
                                quiet
                                note="The last report listed a restorable copy from before installation."
                                items={restorable}
                                disabled={locked}
                                actions={[
                                    {
                                        label: "Restore previous",
                                        icon: Undo2,
                                        onSelect: change("restore"),
                                    },
                                ]}
                            />
                        </>
                    )}
                </div>
            )}
        </section>
    );
}
