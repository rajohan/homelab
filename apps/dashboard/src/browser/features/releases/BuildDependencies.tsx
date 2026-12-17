import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { type MiraChatSettings, miraDefaultChatSettings } from "@homelab/contracts/mira";
import {
    type AvailableSourceUpdate,
    matchSourceUpdates,
    type PrepareSourceUpdates,
} from "@homelab/contracts/sourceDependencies";
import {
    ActionGroup,
    Badge,
    Button,
    ConfirmDialog,
    EmptyState,
    ErrorNotice,
    InventoryToolbar,
    Notice,
    QueryStatus,
    RefreshButton,
    ScrollList,
    SortControl,
    useInventorySort,
    VersionEntry,
} from "@homelab/ui";
import {
    ArrowUpCircle,
    Boxes,
    CircleCheck,
    CircleHelp,
    ExternalLink,
    GitPullRequest,
    PackageSearch,
} from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { nonEmpty } from "../../api/nonEmpty";
import { useJobOperation } from "../jobs/useJobOperation";
import { hasWorkChoices } from "../mira/modelChoices";
import { useWorkChoices } from "../mira/useWorkChoices";
import { WorkSettings } from "../mira/WorkSettings";
import { InventoryFilters } from "../operations/InventoryFilters";
import { useOperation } from "../operations/useOperation";
import { choice } from "../operator/savedViews";
import { ViewSearch } from "../operator/ViewSearch";
import { SourcePreparationResult } from "./SourcePreparationResult";
import { useSourceDependencies } from "./useSourceDependencies";

type Filter = "all" | "available" | "current" | "unverified";

const statuses = {
    available: { label: "Available", tone: "warning" },
    current: { label: "Current", tone: "positive" },
    unknown: { label: "Unavailable", tone: "warning" },
    stale: { label: "Stale", tone: "warning" },
    pending: { label: "Awaiting check", tone: "neutral" },
    disabled: { label: "Not configured", tone: "neutral" },
} as const;

/**
 * Show automatically checked source dependencies alongside the existing software updater.
 * @returns Manifest pins, available upstream versions and source-check freshness.
 */
export function BuildDependencies() {
    const { query, snapshot, items, fresh, available, summary } = useSourceDependencies();
    const [filter, setFilter] = useState<Filter>("all");
    const [search, setSearch] = useState("");
    const refresh = useJobOperation(
        (input: ToolContracts["ops_jobs_run"]["input"], signal) =>
            api.jobs.run.mutate(input, { signal }),
        true
    );
    const [settings, setSettings] = useState<MiraChatSettings>(miraDefaultChatSettings);
    const [selection, setSelection] = useState<{
        request: PrepareSourceUpdates;
        items: AvailableSourceUpdate[];
    }>();
    const choices = useWorkChoices(!!selection);
    const prepare = useOperation((input: PrepareSourceUpdates, signal) =>
        api.mira.tasks.prepareDependency.mutate(input, { signal })
    );
    function statusFor(item: (typeof items)[number]) {
        if (!snapshot) return query.data?.configured ? "pending" : "disabled";
        return fresh ? item.status : "stale";
    }
    function statusBadge(item: (typeof items)[number]) {
        const status = statuses[statusFor(item)];
        return <Badge tone={status.tone}>{status.label}</Badge>;
    }
    function priority(item: (typeof items)[number]) {
        if (item.status === "available") return 0;
        return item.status === "unknown" ? 1 : 2;
    }
    function review(items: AvailableSourceUpdate[], all: boolean) {
        const versions = items.map(({ dependency, pinned, available: version }) => ({
            dependency,
            pinned,
            available: version,
        }));
        const selected = nonEmpty(versions);
        setSettings(miraDefaultChatSettings);
        setSelection({ request: all ? { all: selected } : selected[0], items });
    }
    const selectionChanged =
        selection && !matchSourceUpdates(selection.request, available);
    const needle = search.trim().toLowerCase();
    const versions = items.map((item) => {
        const status = statusFor(item);
        const group =
            status === "available" || status === "current" ? status : "unverified";
        return { item, group };
    });
    const rows = versions
        .filter(
            ({ item, group }) =>
                (filter === "all" || filter === group) &&
                [item.name, item.pinned, fresh && item.available]
                    .filter(Boolean)
                    .join(" ")
                    .toLowerCase()
                    .includes(needle)
        )
        .map(({ item }) => item);
    const count = (group: Filter) => versions.filter((row) => row.group === group).length;
    const { ordered, control } = useInventorySort(rows, [
        { label: "Priority", value: (item) => (fresh ? priority(item) : 0) },
        { label: "Dependency", value: (item) => item.name },
        { label: "In this release", value: (item) => item.pinned },
        { label: "Upstream", value: (item) => (fresh ? item.available : null) },
        { label: "Status", value: (item) => statuses[statusFor(item)].label },
    ]);
    return (
        <>
            <InventoryToolbar
                title="Source dependencies"
                icon={PackageSearch}
                badge={
                    query.isSuccess && !fresh && <Badge tone="warning">{summary}</Badge>
                }
                order={
                    items.length > 0 && (
                        <SortControl label="Source dependencies" {...control} />
                    )
                }
                actions={
                    query.data?.configured && (
                        <ActionGroup>
                            <RefreshButton
                                pendingLabel="Checking"
                                pending={refresh.isPending}
                                disabled={prepare.isPending}
                                onClick={() =>
                                    void refresh
                                        .mutateAsync({
                                            action: "homelab.dependencies",
                                            requestId: crypto.randomUUID(),
                                        })
                                        .then(() => query.refetch())
                                        .catch(() => {})
                                }
                            >
                                Check updates
                            </RefreshButton>
                            {available.length > 1 && (
                                <Button
                                    icon={GitPullRequest}
                                    disabled={refresh.isPending || prepare.isPending}
                                    onClick={() => review(available, true)}
                                >
                                    Prepare all ({available.length})
                                </Button>
                            )}
                        </ActionGroup>
                    )
                }
            >
                {prepare.data && <SourcePreparationResult task={prepare.data} />}
                <QueryStatus query={query} label="Loading dependency updates…" />
                {refresh.isError && <ErrorNotice error={refresh.error} />}
                {items.length > 0 && (
                    <div className="grid min-w-0 items-center gap-3 @min-[64rem]/inventory-tools:grid-cols-[minmax(0,1fr)_15rem]">
                        <InventoryFilters<Filter>
                            label="Filter dependencies"
                            value={filter}
                            onChange={setFilter}
                            items={[
                                {
                                    id: "all",
                                    label: "All",
                                    count: items.length,
                                    icon: Boxes,
                                    tone: "info",
                                },
                                {
                                    id: "available",
                                    label: "Available",
                                    count: fresh ? count("available") : null,
                                    icon: ArrowUpCircle,
                                    tone: "warning",
                                },
                                {
                                    id: "unverified",
                                    label: "Unverified",
                                    count: count("unverified"),
                                    icon: CircleHelp,
                                    tone: "warning",
                                },
                                {
                                    id: "current",
                                    label: "Current",
                                    count: fresh ? count("current") : null,
                                    icon: CircleCheck,
                                    tone: "positive",
                                },
                            ]}
                        />
                        <ViewSearch
                            views={{
                                section: "dependencies",
                                order: control,
                                choices: {
                                    state: choice(
                                        filter,
                                        ["all", "available", "current", "unverified"],
                                        setFilter
                                    ),
                                },
                            }}
                            label="Search dependencies"
                            placeholder="Name or version"
                            value={search}
                            onChange={setSearch}
                        />
                    </div>
                )}
                {query.isSuccess && ordered.length === 0 && (
                    <EmptyState
                        icon={PackageSearch}
                        message={
                            items.length === 0
                                ? "No source dependencies reported."
                                : "No dependencies match these filters."
                        }
                    />
                )}
            </InventoryToolbar>
            <ScrollList
                label="Source dependencies"
                rows={ordered}
                getKey={(item) => item.id}
                framed
                className="rounded-none border-0 bg-transparent"
                renderItem={(item) => {
                    const update = available.find((row) => row.dependency === item.id);
                    return (
                        <VersionEntry
                            name={
                                <a
                                    className="arrow-link inline-block max-w-full rounded-sm font-semibold text-pretty wrap-anywhere text-accent-300 hover:text-link-hover focus-visible:outline-2 focus-visible:outline-accent-300"
                                    href={item.url}
                                    target="_blank"
                                    rel="noreferrer"
                                >
                                    {item.name}
                                    <ExternalLink aria-hidden="true" size={16} />
                                </a>
                            }
                            current={{ label: "In this release", value: item.pinned }}
                            candidate={
                                fresh && item.available
                                    ? { label: "Upstream", value: item.available }
                                    : undefined
                            }
                            status={statusBadge(item)}
                            reserveAction={available.length > 0}
                            action={
                                update && (
                                    <Button
                                        icon={GitPullRequest}
                                        disabled={refresh.isPending || prepare.isPending}
                                        size="sm"
                                        variant="secondary"
                                        aria-label={`Prepare ${item.name} ${update.available}`}
                                        onClick={() => review([update], false)}
                                    >
                                        Prepare
                                    </Button>
                                )
                            }
                        />
                    );
                }}
            />
            {selection && (
                <ConfirmDialog
                    title={
                        selection.items.length === 1
                            ? `Prepare ${selection.items[0]!.name}?`
                            : `Prepare all ${selection.items.length} updates?`
                    }
                    description="The selected agent will verify the versions and open one pull request for review."
                    confirmLabel="Start task"
                    variant="primary"
                    confirmDisabled={refresh.isPending || Boolean(selectionChanged)}
                    onClose={() => setSelection(undefined)}
                    onConfirm={async () => {
                        await prepare.mutateAsync(
                            hasWorkChoices(settings)
                                ? { ...selection.request, settings }
                                : selection.request
                        );
                        setSelection(undefined);
                    }}
                >
                    <ul className="divide-y divide-primary-700 rounded-lg border border-primary-700 bg-surface-card px-3">
                        {selection.items.map((item) => (
                            <li
                                key={item.dependency}
                                className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1 py-2.5 text-sm"
                            >
                                <span className="font-medium text-primary-100">
                                    {item.name}
                                </span>
                                <span className="text-primary-300 tabular-nums">
                                    {item.pinned}{" "}
                                    <span className="text-primary-400">to</span>{" "}
                                    {item.available}
                                </span>
                            </li>
                        ))}
                    </ul>
                    <WorkSettings
                        choices={choices}
                        scope="Task"
                        settings={settings}
                        onChange={setSettings}
                        disabled={prepare.isPending}
                    />
                    {selectionChanged && (
                        <Notice tone="warning">
                            The available updates changed. Close this dialog and review
                            the current versions.
                        </Notice>
                    )}
                </ConfirmDialog>
            )}
        </>
    );
}
