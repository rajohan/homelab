import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    EmptyState,
    ErrorNotice,
    LoadingState,
    RefreshButton,
    SectionPanel,
    SummaryStrip,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { FileCog } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useJobOperation } from "../jobs/useJobOperation";
import type { ConfigurationChange } from "./configurationChange";
import { ConfigurationDialog } from "./ConfigurationDialog";
import { ConfigurationHost } from "./ConfigurationHost";
import { configurationQuery, type HostConfiguration } from "./configurationQuery";

/** Whether a stored report lists anything an operator has to act on.
 * @param report - One host's last report, when it has one.
 * @returns True when a file, unit or account is waiting for a decision.
 */
function needsAttention(report: HostConfiguration["report"]) {
    return (
        report !== null &&
        report !== undefined &&
        [
            report.changed,
            report.removed,
            report.notEnabled,
            report.missing,
            report.guarded,
            report.restartRequired,
            report.retiredAccounts,
        ].some((list) => list.length > 0)
    );
}

/**
 * Review how each host's scripts, units and configuration differ from its installed release.
 * @returns Per-host statuses with a fleet check and individually confirmed changes.
 */
export function ConfigurationPanel() {
    const query = useQuery(configurationQuery);
    const hosts = query.data ?? [];
    const [selected, setSelected] = useState<ConfigurationChange>();
    const attention = hosts.filter((host) => host.error || needsAttention(host.report));
    const failed = hosts.filter((host) => host.error).length;
    const unchecked = hosts.filter((host) => !host.error && !host.report).length;
    const check = useJobOperation(
        (input: ToolContracts["ops_jobs_run"]["input"], signal) =>
            api.jobs.run.mutate(input, { signal }),
        true
    );
    return (
        <SectionPanel
            title="Configuration"
            icon={FileCog}
            actions={
                <RefreshButton
                    pending={check.isPending}
                    pendingLabel="Checking"
                    disabled={query.isError}
                    onClick={() =>
                        void check
                            .mutateAsync({
                                action: "configuration.inspect",
                                requestId: crypto.randomUUID(),
                            })
                            .catch(() => {})
                    }
                >
                    Check
                </RefreshButton>
            }
        >
            {query.isPending && <LoadingState label="Loading host configuration…" />}
            {query.isError && <ErrorNotice error={query.error} />}
            {check.isError && <ErrorNotice error={check.error} />}
            {query.data && hosts.length === 0 && (
                <EmptyState message="No hosts are configured for configuration checks." />
            )}
            {hosts.length > 0 && (
                <>
                    <SummaryStrip
                        label="Host configuration summary"
                        items={[
                            { label: "Hosts", value: hosts.length },
                            {
                                label: "Up to date",
                                value: hosts.length - attention.length - unchecked,
                                tone: "positive",
                            },
                            {
                                label: "Need attention",
                                value: attention.length - failed,
                                attention: attention.length - failed > 0,
                            },
                            {
                                label: "Not verified",
                                value: unchecked + failed,
                                attention: failed > 0,
                            },
                        ]}
                    />
                    <ul
                        aria-label="Host configuration"
                        className="divide-y divide-primary-700 overflow-hidden rounded-lg border border-primary-700"
                    >
                        {[
                            ...attention,
                            ...hosts.filter((host) => !attention.includes(host)),
                        ].map((host) => (
                            <li key={host.source}>
                                <ConfigurationHost
                                    host={host}
                                    disabled={query.isError || check.isPending}
                                    onChange={setSelected}
                                />
                            </li>
                        ))}
                    </ul>
                </>
            )}
            {selected && (
                <ConfigurationDialog
                    change={selected}
                    critical={
                        hosts.find((host) => host.source === selected.source)?.critical ??
                        false
                    }
                    onClose={() => setSelected(undefined)}
                />
            )}
        </SectionPanel>
    );
}
