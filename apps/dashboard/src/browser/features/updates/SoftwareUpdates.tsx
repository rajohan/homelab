import type { TableSort } from "@homelab/contracts/tableSort";
import {
    DataTable,
    EmptyState,
    ErrorNotice,
    FilterBar,
    LoadingState,
    queryRefresh,
    SearchInput,
    Select,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { useState } from "react";

import { api } from "../../api/client";
import {
    listContinuation,
    softwarePage,
    sortedListQuery,
} from "../../api/sortedListQuery";
import { UpdateAction } from "./UpdateAction";
import { UpdateStatus } from "./UpdateStatus";
import { updateVersion } from "./updateVersion";

/**
 * Browse a source's software with bounded network pages and shared virtual scrolling.
 * @param props - Configured source selected by the operator.
 * @returns Version comparison with separately authorized, confirmed installation controls.
 */
export function SoftwareUpdates({
    source,
    unavailable,
    category,
}: {
    readonly source: string;
    readonly unavailable: boolean;
    readonly category: "software" | "toolchains";
}) {
    const [search, setSearch] = useState("");
    const [state, setState] = useState<"attention" | "all">("attention");
    const [sort, setSort] = useState<TableSort | null>(null);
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
                    <SearchInput
                        label="Search software"
                        clearLabel="Clear software search"
                        placeholder="Search software…"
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
                        { value: "all", label: "All software" },
                    ]}
                />
            </FilterBar>
            {query.isLoading && <LoadingState label="Loading software inventory…" />}
            {query.isError && rows.length === 0 && <ErrorNotice error={query.error} />}
            {rows.length > 0 && (
                <DataTable
                    label={
                        category === "toolchains"
                            ? "Toolchain updates"
                            : "Software updates"
                    }
                    compact
                    rows={rows}
                    sort={sort}
                    onSortChange={setSort}
                    getKey={(item) => item.id}
                    columns={[
                        {
                            id: "name",
                            sortValue: (row) => row.name,
                            label: "Software",
                            mobile: "title",
                            render: (item) => (
                                <div>
                                    {item.name}
                                    {item.pinned && (
                                        <p className="text-xs text-primary-400">
                                            Digest pinned
                                        </p>
                                    )}
                                </div>
                            ),
                        },
                        {
                            id: "kind",
                            sortValue: (row) => row.kind,
                            label: "Type",
                            render: (item) => (item.kind === "os" ? "OS" : item.kind),
                        },
                        {
                            id: "installed",
                            sortValue: (row) => row.installed,
                            label: "Installed",
                            render: (item) => (
                                <span
                                    className="wrap-anywhere"
                                    title={item.image ?? item.installed}
                                >
                                    {updateVersion(item, "installed")}
                                </span>
                            ),
                        },
                        {
                            id: "available",
                            sortValue: (row) => row.available,
                            label: "Available",
                            render: (item) => (
                                <span
                                    className="wrap-anywhere"
                                    title={
                                        item.availableImage ?? item.available ?? undefined
                                    }
                                >
                                    {item.available === null &&
                                    !item.rollout &&
                                    !item.availableImage &&
                                    !item.availableVersion
                                        ? "—"
                                        : updateVersion(item, "available")}
                                </span>
                            ),
                        },
                        {
                            id: "status",
                            sortValue: (row) => row.status,
                            label: "Status",
                            render: (item) => <UpdateStatus item={item} stale={stale} />,
                        },
                        ...(rows.some((item) => item.control)
                            ? [
                                  {
                                      id: "actions",
                                      label: "Actions",
                                      mobile: "footer-actions" as const,
                                      render: (item: (typeof rows)[number]) => (
                                          <UpdateAction
                                              key={item.control?.target}
                                              item={item}
                                              disabled={stale}
                                          />
                                      ),
                                  },
                              ]
                            : []),
                    ]}
                    continuation={listContinuation(query, "Loading more software…")}
                />
            )}
            {query.isSuccess && rows.length === 0 && (
                <EmptyState message={emptyMessage} />
            )}
        </div>
    );
}
