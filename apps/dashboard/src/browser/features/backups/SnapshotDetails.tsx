import type { BackupGroup } from "@homelab/contracts/backups";
import type { TableSort } from "@homelab/contracts/tableSort";
import {
    Badge,
    DetailFacts,
    DetailSection,
    EmptyState,
    formatMetric,
    listContinuation,
    Notice,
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
import { BackupActionDialog, type BackupReview } from "./BackupActionDialog";
import { SnapshotList } from "./SnapshotList";

/**
 * Inspect one PBS group with the same sort and pagination for short and long histories.
 * @param props - Snapshot group and availability of the catalog observation.
 * @returns The latest verification evidence, logical size and paged snapshot list.
 */
export function SnapshotDetails({
    group,
    title,
    stale,
}: {
    readonly group: BackupGroup;
    readonly title: string;
    readonly stale: boolean;
}) {
    const [review, setReview] = useState<BackupReview>();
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
    const controls = group.controls;
    const current = Boolean(controls && !controls.busy && !unavailable);
    const selected = review && rows.find((row) => row.createdAt === review.createdAt);
    const matches = Boolean(
        selected &&
        (review?.operation === "verify" ||
            selected.protected === (review?.operation === "unprotect"))
    );
    return (
        <div className="space-y-3">
            {controls?.busy && (
                <Notice tone="neutral">
                    Backup controls are busy. Follow the current job in Worker activity.
                </Notice>
            )}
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
                            label: "Latest logical size",
                            value: (
                                <span title="Before deduplication and compression">
                                    {formatMetric(group.latestSizeBytes, "bytes")}
                                </span>
                            ),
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
                        onReview={controls ? setReview : undefined}
                        disabled={!current}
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
            {review && (
                <BackupActionDialog
                    title={title}
                    group={group}
                    review={review}
                    current={current && matches}
                    onClose={() => setReview(undefined)}
                />
            )}
        </div>
    );
}
