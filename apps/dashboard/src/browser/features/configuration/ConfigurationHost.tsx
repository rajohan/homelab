import { Badge, Button, formatDateTime, HeadingLabel } from "@homelab/ui";
import { Server } from "lucide-react";
import { useId } from "react";

import type { ConfigurationChange } from "./configurationChange";
import { ConfigurationItems } from "./ConfigurationItems";
import type { HostConfiguration } from "./configurationQuery";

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
    // An action is confirmed against a current report, never against one kept from before a failed check.
    const locked = disabled || Boolean(host.error);
    const change = (action: ConfigurationChange["action"]) => (item?: string) =>
        onChange({
            source: host.source,
            host: host.label,
            action,
            ...(item === undefined ? {} : { item }),
        });
    const clear =
        report &&
        outdated.length === 0 &&
        report.missing.length === 0 &&
        report.guarded.length === 0 &&
        report.restartRequired.length === 0 &&
        report.retiredAccounts.length === 0;
    // A guarded file that is in place but has an earlier copy can still be put back.
    const restorable =
        report?.restorable.filter((path) => !report.guarded.includes(path)) ?? [];
    return (
        <section aria-labelledby={heading} className="min-w-0">
            <header className="flex flex-wrap items-center gap-2 border-b border-primary-700 bg-surface-heading px-3 py-2.5 sm:px-4">
                <h3 id={heading} className="min-w-0 font-semibold">
                    <HeadingLabel icon={Server}>{host.label}</HeadingLabel>
                </h3>
                {host.error && <Badge tone="danger">Check failed</Badge>}
                {!report && !host.error && <Badge>Not checked</Badge>}
                {outdated.length > 0 && (
                    <Badge tone="warning">Configuration outdated</Badge>
                )}
                {report && report.missing.length > 0 && (
                    <Badge tone="warning">Configuration missing</Badge>
                )}
                {report && report.guarded.length > 0 && (
                    <Badge tone="warning">Manual approval required</Badge>
                )}
                {report && report.restartRequired.length > 0 && (
                    <Badge tone="warning">Service restart required</Badge>
                )}
                {report && report.retiredAccounts.length > 0 && (
                    <Badge tone="warning">Retired account</Badge>
                )}
                {clear && !host.error && <Badge tone="positive">Up to date</Badge>}
                {outdated.length > 0 && (
                    <Button
                        className="ml-auto"
                        size="sm"
                        variant="secondary"
                        disabled={locked}
                        aria-label={`Apply configuration on ${host.label}`}
                        onClick={() => change("apply")()}
                    >
                        Apply
                    </Button>
                )}
            </header>
            <div className="space-y-3 p-3 sm:px-4">
                <p className="text-xs text-primary-400">
                    {host.checkedAt
                        ? `Checked ${formatDateTime(host.checkedAt)}.`
                        : "Not checked yet."}
                    {host.error && ` ${host.error}`}
                    {host.error &&
                        host.reportedAt &&
                        ` Showing the report from ${formatDateTime(host.reportedAt)}.`}
                </p>
                {report && (
                    <>
                        <ConfigurationItems
                            title="Configuration outdated"
                            note="Apply writes these files, removes the retired ones and enables the units."
                            items={outdated}
                            disabled={locked}
                        />
                        <ConfigurationItems
                            title="Configuration missing"
                            note="These files do not exist on the host yet."
                            items={report.missing}
                            disabled={locked}
                        />
                        <ConfigurationItems
                            title="Manual approval required"
                            note="Firewall, SSH, sudo and database access files are installed one at a time."
                            items={report.guarded}
                            disabled={locked}
                            actions={[
                                {
                                    label: "Approve and install",
                                    onSelect: change("applyGuarded"),
                                },
                                {
                                    label: "Restore previous",
                                    available: (path) => report.restorable.includes(path),
                                    onSelect: change("restore"),
                                },
                            ]}
                        />
                        <ConfigurationItems
                            title="Installed guarded files"
                            note="The content from before the last install is kept."
                            items={restorable}
                            disabled={locked}
                            actions={[
                                {
                                    label: "Restore previous",
                                    onSelect: change("restore"),
                                },
                            ]}
                        />
                        <ConfigurationItems
                            title="Service restart required"
                            note="These units still run with the files of an earlier release."
                            items={report.restartRequired}
                            disabled={locked}
                            actions={[{ label: "Restart", onSelect: change("restart") }]}
                        />
                        <ConfigurationItems
                            title="Retired accounts"
                            note="No release uses these accounts any more."
                            items={report.retiredAccounts}
                            disabled={locked}
                            actions={[
                                {
                                    label: "Remove account",
                                    onSelect: change("retireAccount"),
                                },
                            ]}
                        />
                    </>
                )}
            </div>
        </section>
    );
}
