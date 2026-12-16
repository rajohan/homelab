import { Badge, Button, EmptyState, Timestamp } from "@homelab/ui";
import {
    FileCheck,
    FilePen,
    FileQuestion,
    History,
    RotateCw,
    ShieldAlert,
    ShieldCheck,
    TriangleAlert,
    Undo2,
    UserX,
} from "lucide-react";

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
    return (
        <div className="@container/configuration min-w-0 divide-y divide-primary-700 text-sm">
            <div className="flex flex-wrap items-center gap-2 pb-3 empty:hidden">
                {host.error && <Badge tone="danger">Check failed</Badge>}
                {historical && !host.error && (
                    <Badge tone="warning">Check required</Badge>
                )}
                {host.current &&
                    issues.map((issue) => (
                        <Badge key={issue} tone="warning">
                            {issue}
                        </Badge>
                    ))}
                {clear && host.current && <Badge tone="positive">Up to date</Badge>}
                {host.critical && <Badge tone="warning">Critical host</Badge>}
                {outdated.length > 0 && (
                    <Button
                        className="w-full @min-[25rem]/configuration:ms-auto @min-[25rem]/configuration:w-auto"
                        icon={FileCheck}
                        size="sm"
                        disabled={locked || report?.applyPending === null}
                        aria-label={"Apply configuration on " + host.label}
                        onClick={() => change("apply")()}
                    >
                        Apply changes
                    </Button>
                )}
            </div>
            {!report && !host.error && (
                <EmptyState message="This host has not reported a configuration check yet." />
            )}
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
                                Last report from <Timestamp value={host.reportedAt} />.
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
                        <span>Managed files · {report.managedFiles ?? "Unknown"}</span>
                        {host.reportedAt && (
                            <span>
                                Reported · <Timestamp value={host.reportedAt} />
                            </span>
                        )}
                        {(!report.catalog || report.applyPending === null) && (
                            <p className="col-span-full">
                                Update the host tool and check again before applying
                                changes.
                            </p>
                        )}
                        {report.applyPending && (
                            <p className="col-span-full">
                                The last apply has not finished. Check again after the
                                next 15-minute retry. If it stays pending, inspect
                                homelab-host-files.service.
                            </p>
                        )}
                        {report.catalog && host.catalogMatch !== true && (
                            <p className="col-span-full">
                                Apply uses the files in the installed host tool. Update
                                the tool first to use the target release.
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
                                available: (path) => report.restorable.includes(path),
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
    );
}
