import { compareTableValues } from "@homelab/contracts/tableSort";
import {
    ActionGroup,
    Badge,
    EmptyState,
    ErrorNotice,
    GroupedDirectory,
    LoadingState,
    RefreshButton,
    SectionContent,
    SectionPanel,
    Select,
    SummaryStrip,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { PackageCheck } from "lucide-react";
import { Fragment, useRef, useState } from "react";

import { api } from "../../api/client";
import { useJobOperation } from "../jobs/useJobOperation";
import { ObservationBadge } from "../operations/ObservationBadge";
import { AutomaticUpdates } from "./AutomaticUpdates";
import { RestartStatus } from "./RestartStatus";
import { SoftwareUpdates } from "./SoftwareUpdates";
import { UpdateBatchAction } from "./UpdateBatchAction";
import { summarizeUpdates, updateInventoryQuery } from "./updateInventoryQuery";

/**
 * Present update observations separately from confirmed manual and opt-in automatic installation.
 * @returns Source freshness, software versions and explicitly configured update policies.
 */
export function UpdatesPanel() {
    const [selection, setSelection] = useState("");
    const softwareHeading = useRef<HTMLDivElement>(null);
    const query = useQuery(updateInventoryQuery);
    const check = useJobOperation(
        (requestId: string, signal) =>
            api.updates.check.mutate({ requestId }, { signal }),
        true
    );
    const sources = query.data ?? [];
    const groups = [
        "Security updates",
        "Incomplete checks",
        "Updates available",
        "Up to date",
    ] as const;
    const priority = (item: (typeof sources)[number]) => {
        if (query.isError || item.stale || !item.report) return 1;
        if (item.report.security > 0) return 0;
        if (item.report.unknown > 0) return 1;
        return item.report.available > 0 ? 2 : 3;
    };
    const ordered = sources.toSorted(
        (a, b) =>
            priority(a) - priority(b) || compareTableValues(a.label, b.label, "ascending")
    );
    const { reports, security, available, incompleteSources } = summarizeUpdates(
        query.isError ? [] : sources
    );
    const options = ordered.flatMap((item) => {
        const categories = item.report?.coveredKinds.includes("runtime")
            ? (["software", "toolchains"] as const)
            : (["software"] as const);
        return categories.map((category) => ({
            value: JSON.stringify([item.id, category]),
            label: category === "toolchains" ? `${item.label} · Toolchains` : item.label,
            source: item.id,
            observation: item,
            category,
        }));
    });
    const selected = options.find((item) => item.value === selection) ?? options[0];
    // Keep the first selection stable when a background check reorders sources.
    if (selected && selected.value !== selection) setSelection(selected.value);
    const inspectSource = (item: (typeof sources)[number]) => {
        setSelection(JSON.stringify([item.id, "software"]));
        softwareHeading.current?.focus({
            preventScroll: true,
        });
        softwareHeading.current?.scrollIntoView({
            block: "start",
        });
    };
    const canReview = (item: (typeof sources)[number]) =>
        !query.isError && !item.stale && (item.report?.available ?? 0) > 0;
    const sourceAction = (item: (typeof sources)[number]) =>
        canReview(item) ? (
            <UpdateBatchAction
                source={item.id}
                label={item.label}
                disabled={check.isPending}
            />
        ) : null;
    if (query.isSuccess && sources.length === 0) {
        return (
            <SectionPanel
                title="Update sources"
                icon={PackageCheck}
                badge={
                    <ObservationBadge
                        configured={false}
                        available={false}
                        stale={false}
                    />
                }
                description="Configure update sources on the server to see available packages and security updates."
            >
                {check.error && <ErrorNotice error={check.error} />}
            </SectionPanel>
        );
    }
    return (
        <>
            <SectionPanel
                title="Update sources"
                icon={PackageCheck}
                badge={
                    query.isSuccess &&
                    incompleteSources > 0 && (
                        <Badge tone="warning">Incomplete coverage</Badge>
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
                            {sources.some((item) => canReview(item)) && (
                                <UpdateBatchAction disabled={check.isPending} />
                            )}
                        </ActionGroup>
                    )
                }
            >
                {query.isPending && <LoadingState label="Loading update inventory…" />}
                {query.isError && <ErrorNotice error={query.error} />}
                {check.isError && <ErrorNotice error={check.error} />}
                {sources.length > 0 && (
                    <>
                        <SummaryStrip
                            label="Update inventory counts"
                            items={[
                                {
                                    label: "Available",
                                    value: reports.length > 0 ? available : "—",
                                },
                                {
                                    label: "Security",
                                    attention: !query.isError && security > 0,
                                    value: reports.length > 0 ? security : "—",
                                },
                                {
                                    label: "Incomplete sources",
                                    attention: !query.isError && incompleteSources > 0,
                                    value: query.isError ? "—" : incompleteSources,
                                },
                            ]}
                        />
                        <GroupedDirectory
                            ordered
                            items={ordered}
                            group={(item) => groups[priority(item)]}
                            getKey={(item) => item.id}
                            name={(item) => item.label}
                            detail={(item) =>
                                item.report?.coveredKinds
                                    .map((k) => (k === "os" ? "OS" : k))
                                    .join(" · ")
                            }
                            status={(item) => (
                                <span className="flex flex-wrap items-center gap-2">
                                    {!query.isError &&
                                        !item.stale &&
                                        item.report &&
                                        item.report.available > item.report.security && (
                                            <span className="whitespace-nowrap tabular-nums">
                                                {item.report.available} available
                                            </span>
                                        )}
                                    {item.report &&
                                        !item.stale &&
                                        !query.isError &&
                                        item.report.security > 0 && (
                                            <Badge tone="danger">
                                                {item.report.security} security
                                            </Badge>
                                        )}
                                    {item.report &&
                                        !item.stale &&
                                        !query.isError &&
                                        item.report.unknown > 0 && (
                                            <Badge tone="warning">
                                                {item.report.unknown} not checked
                                            </Badge>
                                        )}
                                    {!query.isError && item.stale && (
                                        <Badge tone="warning">
                                            {item.report ? "Stale check" : "No report"}
                                        </Badge>
                                    )}
                                    {item.restart?.required &&
                                        !item.restart.stale &&
                                        !query.isError && (
                                            <RestartStatus
                                                observation={item.restart}
                                                unavailable={false}
                                            />
                                        )}
                                </span>
                            )}
                            onSelect={inspectSource}
                            actions={sourceAction}
                        />
                    </>
                )}
            </SectionPanel>
            {selected && (
                <div
                    ref={softwareHeading}
                    tabIndex={-1}
                    className="min-w-0 scroll-mt-18 focus-visible:-outline-offset-2"
                >
                    <SectionContent label="Software inventory" embedded>
                        <SectionPanel
                            icon={PackageCheck}
                            title="Software inventory"
                            tableSort
                            badge={
                                <RestartStatus
                                    observation={selected.observation.restart}
                                    unavailable={query.isError}
                                />
                            }
                            actions={
                                <Select
                                    label="Software source"
                                    compact
                                    icon={PackageCheck}
                                    value={selected.value}
                                    onChange={setSelection}
                                    options={options}
                                />
                            }
                        >
                            <Fragment key={selected.value}>
                                {selected.category === "toolchains" && (
                                    <p className="mt-1 text-sm text-primary-400">
                                        Update shared runtimes separately. Version-pinned
                                        projects keep their existing runtime.
                                    </p>
                                )}
                                {selected.observation.report ? (
                                    <SoftwareUpdates
                                        source={selected.source}
                                        category={selected.category}
                                        unavailable={
                                            query.isError || selected.observation.stale
                                        }
                                    />
                                ) : (
                                    <EmptyState message="Waiting for this source to report its first package inventory." />
                                )}
                                <AutomaticUpdates
                                    sourceLabel={selected.observation.label}
                                    source={selected.source}
                                    category={selected.category}
                                />
                            </Fragment>
                        </SectionPanel>
                    </SectionContent>
                </div>
            )}
        </>
    );
}
