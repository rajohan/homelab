import type { OpsUpdatesListInput } from "@homelab/contracts/generated/tools";
import type { TableSort } from "@homelab/contracts/tableSort";
import {
    EmptyState,
    FilterBar,
    listContinuation,
    queryRefresh,
    QueryStatus,
    Select,
    SortedList,
    sortedListQuery,
    VersionEntry,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { useState } from "react";

import { api } from "../../api/client";
import { softwarePage } from "../../api/tablePages";
import { choice } from "../operator/savedViews";
import { ViewSearch } from "../operator/ViewSearch";
import { UpdateAction } from "./UpdateAction";
import { UpdateStatus } from "./UpdateStatus";
import { updateVersion } from "./updateVersion";

const fields = [
    { value: "name", label: "Software" },
    { value: "kind", label: "Type" },
    { value: "installed", label: "Installed" },
    { value: "available", label: "Available" },
    { value: "status", label: "Status" },
];

const initialSort: TableSort = { id: "name", direction: "ascending" };

/** Server-side package filter, applied to the complete source before paging. */
export type PackageFilter = NonNullable<OpsUpdatesListInput["state"]>;

/**
 * Browse a source's software with bounded network pages and shared virtual scrolling.
 * @param props - Configured source selected by the operator.
 * @returns Version comparison with separately authorized, confirmed installation controls.
 */
export function SoftwareUpdates({
    source,
    unavailable,
    category,
    initial,
}: {
    readonly source: string;
    readonly unavailable: boolean;
    readonly category: "all" | "software" | "toolchains";
    readonly initial: PackageFilter;
}) {
    const [search, setSearch] = useState("");
    const [state, setState] = useState<PackageFilter>(initial);
    const [sort, setSort] = useState(initialSort);
    const query = useInfiniteQuery({
        ...sortedListQuery(
            ["operations", "updates", source, search, state, category],
            sort
        ),
        queryFn: ({ pageParam, signal }) =>
            api.updates.list.query(
                {
                    source,
                    category,
                    search,
                    state,
                    ...softwarePage(pageParam, sort),
                },
                { signal }
            ),
        ...queryRefresh("normal"),
        retry: false,
    });
    const rows = query.data?.pages.flatMap((page) => page.items) ?? [];
    const hasActions = rows.some((item) => item.status !== "current" && item.control);
    const stale =
        unavailable ||
        query.isError ||
        (query.data?.pages.some((page) => page.stale) ?? true);
    let emptyMessage = "No packages reported in this view.";
    if (search) emptyMessage = "No matching software.";
    else if (state === "attention" && !stale)
        emptyMessage = "No updates or unchecked packages in this view.";
    return (
        <div className="space-y-4">
            <FilterBar
                search={
                    <ViewSearch
                        views={{
                            section: "software",
                            order: {
                                sort,
                                options: fields,
                                onChange: setSort,
                                initialSort,
                            },
                            choices: {
                                status: choice(
                                    state,
                                    [
                                        "attention",
                                        "available",
                                        "security",
                                        "unknown",
                                        "held",
                                        "all",
                                    ],
                                    setState
                                ),
                            },
                        }}
                        label="Search software"
                        clearLabel="Clear software search"
                        placeholder="Search software…"
                        maxLength={160}
                        value={search}
                        onChange={setSearch}
                    />
                }
            >
                <Select
                    label="Show"
                    value={state}
                    onChange={setState}
                    options={[
                        { value: "attention", label: "Updates or unknown" },
                        { value: "available", label: "Available updates" },
                        { value: "security", label: "Security updates" },
                        { value: "unknown", label: "Not checked" },
                        { value: "held", label: "Held packages" },
                        { value: "all", label: "All software" },
                    ]}
                />
            </FilterBar>
            {stale && rows.length > 0 && !query.isError && (
                <p className="text-sm text-amber-300">
                    Showing the last inventory. Check updates before installing.
                </p>
            )}
            {(rows.length === 0 || query.isRefetchError) && (
                <QueryStatus query={query} label="Loading software inventory…" />
            )}
            {rows.length > 0 && (
                <SortedList
                    label={
                        category === "toolchains"
                            ? "Toolchain updates"
                            : "Software updates"
                    }
                    framed
                    rows={rows}
                    sort={sort}
                    onSortChange={setSort}
                    getKey={(item) => item.id}
                    fields={fields}
                    renderItem={(item) => (
                        <VersionEntry
                            name={item.name}
                            detail={
                                <>
                                    {item.kind === "os" ? "OS" : item.kind}
                                    {item.pinned && " · Digest pinned"}
                                </>
                            }
                            current={{
                                label: "Installed",
                                value: updateVersion(item, "installed"),
                                title: item.image ?? item.installed,
                            }}
                            candidate={
                                item.available !== null ||
                                item.rollout ||
                                item.availableImage ||
                                item.availableVersion
                                    ? {
                                          label: "Available",
                                          value: updateVersion(item, "available"),
                                          title:
                                              item.availableImage ??
                                              item.available ??
                                              undefined,
                                      }
                                    : undefined
                            }
                            status={<UpdateStatus item={item} stale={stale} />}
                            reserveAction={hasActions}
                            action={
                                item.status !== "current" &&
                                item.control && (
                                    <UpdateAction
                                        source={source}
                                        key={item.control.target}
                                        item={item}
                                        disabled={stale}
                                    />
                                )
                            }
                            reason={
                                item.status !== "current" &&
                                (item.control
                                    ? !item.control.allowed && item.control.reason
                                    : !stale &&
                                      item.status === "available" &&
                                      "No single installer matches this package.")
                            }
                        />
                    )}
                    continuation={listContinuation(
                        query,
                        "Loading more software…",
                        "next"
                    )}
                />
            )}
            {query.isSuccess && rows.length === 0 && (
                <EmptyState message={emptyMessage} />
            )}
        </div>
    );
}
