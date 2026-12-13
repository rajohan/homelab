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
import { configurationQuery } from "./configurationQuery";
import { configurationSummary } from "./configurationStatus";

/**
 * Review how each host's scripts, units and configuration differ from its installed release.
 * @returns Per-host statuses with a fleet check and individually confirmed changes.
 */
export function ConfigurationPanel() {
    const query = useQuery(configurationQuery);
    const hosts = (query.data ?? []).map((host) =>
        query.isError ? { ...host, current: false } : host
    );
    const [selected, setSelected] = useState<ConfigurationChange>();
    const { attention, failed, stale, unchecked, clear } = configurationSummary(hosts);
    const selectedHost = hosts.find((host) => host.source === selected?.source);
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
                    pending={check.isPending || (query.isError && query.isFetching)}
                    pendingLabel={query.isError ? "Loading" : "Checking"}
                    onClick={() => {
                        if (query.isError) {
                            void query.refetch();
                            return;
                        }
                        void check
                            .mutateAsync({
                                action: "configuration.inspect",
                                requestId: crypto.randomUUID(),
                            })
                            .catch(() => {});
                    }}
                >
                    {query.isError ? "Try again" : "Check"}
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
                                value: clear.length,
                                tone: "positive",
                            },
                            {
                                label: "Need attention",
                                value: attention.length,
                                attention: attention.length > 0,
                            },
                            {
                                label: "No current check",
                                value: unchecked.length + failed.length + stale.length,
                                attention: failed.length + stale.length > 0,
                            },
                        ]}
                    />
                    <ul
                        aria-label="Host configuration"
                        className="divide-y divide-primary-700 overflow-hidden rounded-lg border border-primary-700"
                    >
                        {[...attention, ...failed, ...stale, ...unchecked, ...clear].map(
                            (host) => (
                                <li key={host.source}>
                                    <ConfigurationHost
                                        host={host}
                                        disabled={query.isError || check.isPending}
                                        onChange={setSelected}
                                    />
                                </li>
                            )
                        )}
                    </ul>
                </>
            )}
            {selected && (
                <ConfigurationDialog
                    change={selected}
                    critical={selectedHost?.critical ?? false}
                    current={Boolean(
                        selectedHost?.current &&
                        selectedHost.checkedAt === selected.checkedAt
                    )}
                    onClose={() => setSelected(undefined)}
                />
            )}
        </SectionPanel>
    );
}
