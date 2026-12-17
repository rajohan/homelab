import { compareTableValues } from "@homelab/contracts/tableSort";
import {
    ActionGroup,
    Badge,
    EmptyState,
    ErrorNotice,
    InventoryToolbar,
    QueryStatus,
    RefreshButton,
    ScrollList,
    SortControl,
    useInventorySort,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import {
    ArrowUpCircle,
    CircleHelp,
    PackageCheck,
    Server,
    ShieldAlert,
} from "lucide-react";
import { useState } from "react";
import * as v from "valibot";

import { api } from "../../api/client";
import {
    useInspectorRoute,
    useInspectorSelection,
} from "../../layout/useInspectorSelection";
import { useJobOperation } from "../jobs/useJobOperation";
import { restartLocation } from "../maintenance/restartLocation";
import { InventoryFilters } from "../operations/InventoryFilters";
import { InventoryRow } from "../operations/InventoryRow";
import { ObservationBadge } from "../operations/ObservationBadge";
import { choice } from "../operator/savedViews";
import { ViewButton } from "../operator/ViewButton";
import { SourceInventory, type SourceSelection } from "./SourceInventory";
import { UpdateBatchAction } from "./UpdateBatchAction";
import {
    summarizeUpdates,
    updateInventoryQuery,
    type UpdateSource,
} from "./updateInventoryQuery";

type Filter = "all" | "updates" | "security" | "incomplete";

function priority(source: UpdateSource) {
    if (source.stale || !source.report) return 1;
    if (source.report.security > 0) return 0;
    if (source.report.unknown > 0) return 1;
    return source.report.available > 0 ? 2 : 3;
}

function initialView(
    filter: Filter,
    report: UpdateSource["report"]
): SourceSelection["show"] {
    if (!report) return "attention";
    if (filter === "security") return "security";
    if (filter === "updates") return "available";
    if (filter === "incomplete") return "unknown";
    return report.available || report.unknown ? "attention" : "all";
}

function sourceStatus(item: UpdateSource, unavailable: boolean) {
    if (unavailable) return <Badge tone="warning">Stale</Badge>;
    if (!item.report) return <Badge>No report</Badge>;
    if (item.stale) return <Badge tone="warning">Stale</Badge>;
    const { available, security, unknown } = item.report;
    if (security) return <Badge tone="danger">{security} security</Badge>;
    if (available) return <Badge tone="warning">{available} available</Badge>;
    if (unknown) return <Badge tone="warning">Incomplete</Badge>;
    return <Badge tone="positive">Up to date</Badge>;
}

/**
 * Separate the scope of a fleet update from the source and package being inspected.
 * @returns Fresh totals, independently selectable hosts and confirmation controls.
 */
export function UpdatesPanel() {
    const [local, choose] = useInspectorSelection<SourceSelection>();
    const { source } = v.parse(restartLocation, useSearch({ from: "/updates" }));
    const navigate = useNavigate({ from: "/updates" });
    function clearSource() {
        void navigate({
            search: {},
            hash: true,
            replace: true,
            hashScrollIntoView: false,
            resetScroll: false,
        });
    }
    useInspectorRoute(source, clearSource);
    function select(item: SourceSelection | undefined) {
        if (!item && source) clearSource();
        choose(item);
    }
    const [filter, setFilter] = useState<Filter>("all");
    const query = useQuery(updateInventoryQuery);
    const check = useJobOperation(
        (requestId: string, signal) =>
            api.updates.check.mutate({ requestId }, { signal }),
        true
    );
    const sources = (query.data ?? []).toSorted((a, b) =>
        compareTableValues(a.label, b.label, "ascending")
    );
    const { reports, security, available, incompleteSources } = summarizeUpdates(
        query.isError ? [] : sources
    );
    const current = (item: UpdateSource) =>
        !query.isError && !item.stale ? item.report : null;
    const linked = sources.find((item) => item.id === source);
    const selection: SourceSelection | undefined = source
        ? {
              source,
              category: "all",
              show: linked ? initialView("all", current(linked)) : "all",
          }
        : local;
    const rows = sources.filter((item) => {
        const report = current(item);
        if (filter === "updates") return Boolean(report?.available);
        if (filter === "security") return Boolean(report?.security);
        if (filter === "incomplete") return !report || report.unknown > 0;
        return true;
    });
    const { ordered, control } = useInventorySort(rows, [
        { label: "Priority", value: (item) => (query.isError ? 1 : priority(item)) },
        { label: "Source", value: (item) => item.label },
        { label: "Updates", value: (item) => current(item)?.available },
        { label: "Security", value: (item) => current(item)?.security },
        { label: "Reported", value: (item) => item.report?.capturedAt },
    ]);
    const missing = query.isSuccess && sources.length === 0;
    return (
        <>
            <InventoryToolbar
                primary={
                    <ViewButton
                        section="updates"
                        order={control}
                        choices={{
                            scope: choice(
                                filter,
                                ["all", "updates", "security", "incomplete"],
                                setFilter
                            ),
                        }}
                    />
                }
                title="Update sources"
                icon={PackageCheck}
                badge={
                    missing && (
                        <ObservationBadge
                            configured={false}
                            available={false}
                            stale={false}
                        />
                    )
                }
                order={
                    sources.length > 0 && (
                        <SortControl label="Update sources" {...control} />
                    )
                }
                actions={
                    sources.length > 0 && (
                        <ActionGroup>
                            <RefreshButton
                                pendingLabel="Checking"
                                pending={check.isPending}
                                disabled={query.isError}
                                onClick={() => check.mutate(crypto.randomUUID())}
                            >
                                Check updates
                            </RefreshButton>
                            {available > 0 && (
                                <UpdateBatchAction disabled={check.isPending} />
                            )}
                        </ActionGroup>
                    )
                }
            >
                <QueryStatus query={query} label="Loading update inventory…" />
                {check.isError && <ErrorNotice error={check.error} />}
                {missing && (
                    <EmptyState
                        icon={PackageCheck}
                        message="Configure update sources on the server to see available packages and security updates."
                    />
                )}
                {sources.length > 0 && (
                    <InventoryFilters<Filter>
                        label="Filter update sources"
                        value={filter}
                        onChange={setFilter}
                        items={[
                            {
                                id: "all",
                                label: "All sources",
                                count: sources.length,
                                icon: Server,
                                tone: "info",
                            },
                            {
                                id: "updates",
                                label: "Available",
                                count: reports.length > 0 ? available : null,
                                icon: ArrowUpCircle,
                                tone: "warning",
                                hint: "Sources with available package updates",
                            },
                            {
                                id: "security",
                                label: "Security",
                                count: reports.length > 0 ? security : null,
                                icon: ShieldAlert,
                                tone: "danger",
                                hint: "Sources with security updates",
                            },
                            {
                                id: "incomplete",
                                label: "Incomplete",
                                count: query.isError ? null : incompleteSources,
                                icon: CircleHelp,
                                tone: "warning",
                                hint: "Sources with missing or incomplete checks",
                            },
                        ]}
                    />
                )}
                {sources.length > 0 && rows.length === 0 && (
                    <EmptyState message="No update sources match this filter." />
                )}
            </InventoryToolbar>
            <ScrollList
                label="Update sources"
                rows={ordered}
                triggerPrefix="update-source"
                framed
                className="rounded-none border-0 bg-transparent"
                getKey={(item) => item.id}
                renderItem={(item) => {
                    const report = current(item);
                    return (
                        <InventoryRow
                            id={"update-source-" + item.id}
                            title={item.label}
                            icon={<Server size={18} />}
                            selected={selection?.source === item.id}
                            onSelect={() =>
                                select({
                                    source: item.id,
                                    category: "all",
                                    show: initialView(filter, report),
                                })
                            }
                            status={sourceStatus(item, query.isError)}
                            time={item.report?.capturedAt ?? null}
                            timeLabel={item.report ? "Reported" : ""}
                            reserveAction={available > 0 ? "icon" : undefined}
                            accessory={
                                !!report?.available && (
                                    <UpdateBatchAction
                                        source={item.id}
                                        label={item.label}
                                        disabled={check.isPending}
                                    />
                                )
                            }
                        >
                            {item.report && (
                                <span>
                                    {item.report.coveredKinds
                                        .map((kind) => (kind === "os" ? "OS" : kind))
                                        .join(" · ")}
                                </span>
                            )}
                            {report && (
                                <span>
                                    {report.total}{" "}
                                    {report.total === 1 ? "package" : "packages"}
                                </span>
                            )}
                            {report &&
                                report.security > 0 &&
                                report.available > report.security && (
                                    <span className="text-amber-300">
                                        {report.available} available
                                    </span>
                                )}
                            {!!report?.unknown && (
                                <span className="text-amber-300">
                                    {report.unknown} not checked
                                </span>
                            )}
                            {!query.isError &&
                                item.restart?.required &&
                                !item.restart.stale && (
                                    <span className="text-amber-300">
                                        Restart required
                                    </span>
                                )}
                        </InventoryRow>
                    );
                }}
            />
            {selection && !query.isPending && (
                <SourceInventory
                    sources={sources}
                    selection={selection}
                    unavailable={query.isError}
                    onSelect={select}
                    onClose={() => select(undefined)}
                />
            )}
        </>
    );
}
