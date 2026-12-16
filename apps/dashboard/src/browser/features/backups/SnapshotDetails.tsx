import type { BackupGroup } from "@homelab/contracts/backups";
import type { TableSort } from "@homelab/contracts/tableSort";
import {
    Badge,
    DetailFacts,
    DetailSection,
    EmptyState,
    formatMetric,
    listContinuation,
    queryRefresh,
    QueryStatus,
    SortControl,
    sortedListQuery,
    Timestamp,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Layers } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { snapshotPage } from "../../api/tablePages";
import { SnapshotList } from "./SnapshotList";

/**
 * Inspect one PBS group with the same sort and pagination for short and long histories.
 * @param props - Snapshot group and availability of the catalog observation.
 * @returns The latest verification evidence, logical size and paged snapshot list.
 */
export function SnapshotDetails({
    group,
    stale,
}: {
    readonly group: BackupGroup;
    readonly stale: boolean;
}) {
    const [sort, setSort] = useState<TableSort>({
        id: "created",
        direction: "descending",
    });
    const query = useInfiniteQuery({
        ...sortedListQuery(["operations", "snapshots", group.id], sort),
        queryFn: ({ pageParam, signal }) =>
            api.backups.snapshots.query(
                { groupId: group.id, ...snapshotPage(pageParam, sort) },
                { signal }
            ),
        ...queryRefresh("normal"),
        retry: false,
    });
    const rows = query.data?.pages.flatMap((page) => page.snapshots) ?? [];
    const unavailable =
        stale || query.isError || (query.data?.pages.some((page) => page.stale) ?? true);
    const summary = unavailable ? undefined : group.summary;
    return (
        <div className="space-y-3">
            <DetailSection
                icon={Layers}
                title="Snapshots"
                count={group.snapshotCount}
                framed={false}
                actions={
                    rows.length > 0 && (
                        <div className="ms-auto max-w-full">
                            <SortControl
                                label="snapshots"
                                sort={sort}
                                onChange={setSort}
                                options={[
                                    { value: "created", label: "Created" },
                                    { value: "size", label: "Logical size" },
                                    { value: "verification", label: "Verification" },
                                    { value: "protected", label: "Protected" },
                                ]}
                            />
                        </div>
                    )
                }
            >
                <DetailFacts
                    layout="row"
                    items={[
                        {
                            label: "Logical size",
                            value: formatMetric(group.latestSizeBytes, "bytes"),
                            detail: "Latest snapshot before deduplication",
                        },
                        ...(summary
                            ? [
                                  {
                                      label: "Latest verified copy",
                                      value: summary.lastVerifiedAt ? (
                                          <Timestamp value={summary.lastVerifiedAt} />
                                      ) : (
                                          "None"
                                      ),
                                  },
                                  {
                                      label: "Protected",
                                      value:
                                          summary.protected +
                                          " of " +
                                          group.snapshotCount,
                                  },
                              ]
                            : []),
                    ]}
                />
                {rows.length === 0 && (
                    <QueryStatus query={query} label="Loading snapshots…" />
                )}
                {unavailable && !query.isPending && !query.isError && (
                    <Badge tone="warning">Snapshot status unavailable</Badge>
                )}
                {rows.length > 0 ? (
                    <SnapshotList
                        snapshots={rows}
                        unavailable={unavailable}
                        continuation={listContinuation(query, "Loading snapshots…")}
                    />
                ) : (
                    !query.isPending &&
                    !query.isError &&
                    !unavailable && (
                        <EmptyState message="No snapshots are available for this backup group." />
                    )
                )}
            </DetailSection>
        </div>
    );
}
