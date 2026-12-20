import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    Badge,
    EmptyState,
    ErrorNotice,
    Inspector,
    InventoryToolbar,
    QueryStatus,
    RefreshButton,
    ScrollList,
    SortControl,
    useInventorySort,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import {
    CircleCheck,
    CircleHelp,
    FileCog,
    FileWarning,
    Server,
    ShieldAlert,
} from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { useJobOperation } from "../jobs/useJobOperation";
import { InventoryFilters } from "../operations/InventoryFilters";
import { InventoryRow } from "../operations/InventoryRow";
import { choice } from "../operator/savedViews";
import { ViewButton } from "../operator/ViewButton";
import type { ConfigurationChange } from "./configurationChange";
import { ConfigurationDialog } from "./ConfigurationDialog";
import { ConfigurationHost } from "./ConfigurationHost";
import { configurationQuery, type HostConfiguration } from "./configurationQuery";
import { configurationIssues, configurationSummary } from "./configurationStatus";

type Filter = "all" | "attention" | "unchecked" | "current";

function hostStatus(host: HostConfiguration, issues: string[]) {
    if (host.error) return <Badge tone="danger">Check failed</Badge>;
    if (!host.report) return <Badge>Not checked</Badge>;
    if (!host.current) return <Badge tone="warning">Stale</Badge>;
    if (issues.length > 0)
        return (
            <Badge tone="warning">
                {issues.length === 1 ? "Needs attention" : `${issues.length} issues`}
            </Badge>
        );
    return <Badge tone="positive">Up to date</Badge>;
}

/**
 * Review how each host's files, units and accounts differ from its installed release.
 * @returns A filterable directory and the selected host's live, individually confirmed changes.
 */
export function ConfigurationPanel() {
    const query = useQuery(configurationQuery);
    const hosts = (query.data ?? []).map((host) =>
        query.isError ? { ...host, current: false } : host
    );
    const [source, open] = useInspectorSelection<string>();
    const [selected, setSelected] = useState<ConfigurationChange>();
    const [filter, setFilter] = useState<Filter>("all");
    const { attention, failed, stale, unchecked, clear } = configurationSummary(hosts);
    const missing = [...failed, ...stale, ...unchecked];
    const groups = {
        all: [...attention, ...missing, ...clear],
        attention,
        unchecked: missing,
        current: clear,
    };
    const priority = new Map(groups.all.map((host, index) => [host, index]));
    const { ordered, control } = useInventorySort(groups[filter], [
        { label: "Priority", value: (host) => priority.get(host) },
        { label: "Host", value: (host) => host.label },
        { label: "Files", value: (host) => host.report?.managedFiles },
        { label: "Reported", value: (host) => host.reportedAt },
    ]);
    const inspecting = hosts.find((host) => host.source === source);
    const selectedHost = hosts.find((host) => host.source === selected?.source);
    const check = useJobOperation(
        (input: ToolContracts["ops_jobs_run"]["input"], signal) =>
            api.jobs.run.mutate(input, { signal }),
        true
    );
    return (
        <>
            <InventoryToolbar
                primary={
                    <ViewButton
                        section="configuration"
                        order={control}
                        choices={{
                            scope: choice(
                                filter,
                                ["all", "attention", "unchecked", "current"],
                                setFilter
                            ),
                        }}
                    />
                }
                title="Configuration"
                icon={FileCog}
                order={
                    hosts.length > 0 && (
                        <SortControl label="Host configuration" {...control} />
                    )
                }
                actions={
                    query.isSuccess &&
                    hosts.length > 0 && (
                        <RefreshButton
                            pending={check.isPending}
                            pendingLabel="Checking"
                            onClick={() =>
                                check.mutate({
                                    action: "configuration.inspect",
                                    requestId: crypto.randomUUID(),
                                })
                            }
                        >
                            Check
                        </RefreshButton>
                    )
                }
            >
                <QueryStatus query={query} label="Loading host configuration…" />
                {check.isError && <ErrorNotice error={check.error} />}
                {hosts.length > 0 && (
                    <InventoryFilters<Filter>
                        label="Filter host configuration"
                        value={filter}
                        onChange={setFilter}
                        items={[
                            {
                                id: "all",
                                label: "All hosts",
                                count: hosts.length,
                                icon: Server,
                                tone: "info",
                            },
                            {
                                id: "attention",
                                label: "Attention",
                                count: attention.length,
                                icon: FileWarning,
                                tone: "warning",
                            },
                            {
                                id: "unchecked",
                                label: "Unverified",
                                count: missing.length,
                                icon: CircleHelp,
                                tone: failed.length > 0 ? "danger" : "warning",
                            },
                            {
                                id: "current",
                                label: "Up to date",
                                count: clear.length,
                                icon: CircleCheck,
                                tone: "positive",
                            },
                        ]}
                    />
                )}
                {query.isSuccess && ordered.length === 0 && (
                    <EmptyState
                        icon={FileCog}
                        message={
                            hosts.length === 0
                                ? "No hosts are configured for configuration checks."
                                : "No hosts match this filter."
                        }
                    />
                )}
            </InventoryToolbar>
            <ScrollList
                label="Host configuration"
                triggerPrefix="configuration"
                rows={ordered}
                getKey={(host) => host.source}
                framed
                className="rounded-none border-0 bg-transparent"
                renderItem={(host) => {
                    const issues = configurationIssues(host);
                    const report = host.report;
                    return (
                        <InventoryRow
                            id={"configuration-" + host.source}
                            title={host.label}
                            icon={
                                host.critical ? (
                                    <ShieldAlert size={18} />
                                ) : (
                                    <Server size={18} />
                                )
                            }
                            selected={source === host.source}
                            onSelect={() => open(host.source)}
                            status={hostStatus(host, issues)}
                            time={host.reportedAt}
                            timeLabel={host.reportedAt ? "Reported" : ""}
                        >
                            {host.critical && (
                                <span className="sr-only">Critical host</span>
                            )}
                            {host.current && issues[0] && (
                                <span className="text-amber-300">{issues[0]}</span>
                            )}
                            {typeof report?.managedFiles === "number" && (
                                <span>
                                    {report.managedFiles} managed{" "}
                                    {report.managedFiles === 1 ? "file" : "files"}
                                </span>
                            )}
                            {report?.toolVersion && (
                                <span>Host tool {report.toolVersion}</span>
                            )}
                            {(!report?.toolVersion ||
                                report.toolVersion !== host.desiredVersion) && (
                                <span>Target {host.desiredVersion}</span>
                            )}
                        </InventoryRow>
                    );
                }}
            />
            {source && (
                <Inspector
                    key={source}
                    title={inspecting?.label ?? "Configuration"}
                    icon={FileCog}
                    triggerId={"configuration-" + source}
                    returnTo="configuration"
                    onClose={() => open(undefined)}
                >
                    {inspecting ? (
                        <ConfigurationHost
                            host={inspecting}
                            disabled={query.isError || check.isPending}
                            onChange={setSelected}
                        />
                    ) : (
                        <EmptyState message="This host is no longer available." />
                    )}
                </Inspector>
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
        </>
    );
}
