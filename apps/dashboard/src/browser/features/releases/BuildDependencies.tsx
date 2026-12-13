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
    DataTable,
    ErrorNotice,
    LoadingState,
    Notice,
    RefreshButton,
    SectionPanel,
} from "@homelab/ui";
import { ExternalLink, GitPullRequest, PackageSearch } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { nonEmpty } from "../../api/nonEmpty";
import { useJobOperation } from "../jobs/useJobOperation";
import { hasWorkChoices } from "../mira/modelChoices";
import { WorkSettings } from "../mira/WorkSettings";
import { useOperation } from "../operations/useOperation";
import { SourcePreparationResult } from "./SourcePreparationResult";
import { useSourceDependencies } from "./useSourceDependencies";

const statuses = {
    available: { label: "Update available", tone: "warning" },
    current: { label: "Current", tone: "positive" },
    unknown: { label: "Check unavailable", tone: "warning" },
    stale: { label: "Outdated check", tone: "warning" },
    pending: { label: "Awaiting check", tone: "neutral" },
    disabled: { label: "Not configured", tone: "neutral" },
} as const;

/**
 * Show automatically checked source dependencies alongside the existing software updater.
 * @returns Manifest pins, available upstream versions and source-check freshness.
 */
export function BuildDependencies() {
    const { query, snapshot, items, fresh, available, unknown, summary } =
        useSourceDependencies();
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
    const freshTone = available.length > 0 ? "info" : "positive";
    const tone = !fresh || unknown > 0 ? "warning" : freshTone;
    return (
        <SectionPanel
            tableSort
            title="Source dependencies"
            icon={PackageSearch}
            badge={
                !query.isPending &&
                !query.isError && (
                    <Badge tone={tone}>
                        {summary}
                        {unknown > 0 && ` · ${unknown} unavailable`}
                    </Badge>
                )
            }
            actions={
                <ActionGroup>
                    <RefreshButton
                        pendingLabel="Checking"
                        pending={refresh.isPending}
                        disabled={!query.data?.configured || prepare.isPending}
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
            }
        >
            {prepare.data && <SourcePreparationResult task={prepare.data} />}
            {query.isPending && <LoadingState label="Loading dependency updates…" />}
            {query.isError && <ErrorNotice error={query.error} />}
            {refresh.isError && <ErrorNotice error={refresh.error} />}
            {items.length > 0 && (
                <DataTable
                    label="Source dependencies"
                    className="@max-3xl:[&_[data-slot=status]]:justify-self-start"
                    compact
                    rows={
                        fresh
                            ? items.toSorted((a, b) => priority(a) - priority(b))
                            : items
                    }
                    getKey={(item) => item.id}
                    columns={[
                        {
                            id: "name",
                            label: "Dependency",
                            mobile: "title",
                            sortValue: (item) => item.name,
                            render: (item) => (
                                <a
                                    className="inline-flex max-w-full items-center gap-1.5 rounded-sm font-semibold text-primary-100 underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-accent-400"
                                    href={item.url}
                                    target="_blank"
                                    rel="noreferrer"
                                >
                                    <span className="min-w-0 wrap-anywhere">
                                        {item.name}
                                    </span>
                                    <ExternalLink
                                        aria-hidden="true"
                                        className="size-3 shrink-0 text-primary-400"
                                    />
                                </a>
                            ),
                        },
                        {
                            id: "pinned",
                            label: "In this release",
                            sortValue: (item) => item.pinned,
                            render: (item) => item.pinned,
                        },
                        {
                            id: "available",
                            label: "Upstream",
                            sortValue: (item) => item.available,
                            render: (item) =>
                                fresh ? (item.available ?? "Unavailable") : "Unknown",
                        },
                        {
                            id: "status",
                            label: "Status",
                            mobile: "status",
                            sortValue: (item) => statuses[statusFor(item)].label,
                            render: statusBadge,
                        },
                        ...(available.length > 0
                            ? [
                                  {
                                      id: "review",
                                      label: "Prepare update",
                                      hideLabel: true,
                                      mobile: "footer-actions" as const,
                                      render: (item: (typeof items)[number]) => {
                                          const update = available.find(
                                              (row) => row.dependency === item.id
                                          );
                                          return (
                                              update && (
                                                  <Button
                                                      icon={GitPullRequest}
                                                      disabled={
                                                          refresh.isPending ||
                                                          prepare.isPending
                                                      }
                                                      size="sm"
                                                      variant="secondary"
                                                      className="@max-3xl:w-full"
                                                      aria-label={`Prepare ${item.name} ${update.available}`}
                                                      onClick={() =>
                                                          review([update], false)
                                                      }
                                                  >
                                                      Prepare
                                                  </Button>
                                              )
                                          );
                                      },
                                  },
                              ]
                            : []),
                    ]}
                />
            )}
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
        </SectionPanel>
    );
}
