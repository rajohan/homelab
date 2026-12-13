import type { BackupGroup } from "@homelab/contracts/backups";
import type { TableSort } from "@homelab/contracts/tableSort";
import {
    Badge,
    DetailFacts,
    DetailSection,
    ErrorNotice,
    formatMetric,
    LoadingState,
    Modal,
    queryRefresh,
    SortControl,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Archive, Layers } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import {
    listContinuation,
    snapshotPage,
    sortedListQuery,
} from "../../api/sortedListQuery";
import { SnapshotList } from "./SnapshotList";

/**
 * Inspect retained snapshot metadata with automatic bounded continuation, never archive access.
 * @returns Group metadata and a single scrollable snapshot list inside the shared modal.
 */
export function SnapshotDetails({
    group,
    stale,
    onClose,
}: {
    readonly group: BackupGroup;
    readonly stale: boolean;
    readonly onClose: () => void;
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
    return (
        <Modal size="detail" title={group.name} onClose={onClose}>
            <div className="space-y-4">
                <DetailSection icon={Archive} title="Backup group">
                    <DetailFacts
                        items={[
                            { label: "Datastore", value: group.datastore },
                            { label: "Namespace", value: group.namespace || "Root" },
                            { label: "Snapshots", value: group.snapshotCount },
                            {
                                label: "Latest snapshot size",
                                value: formatMetric(group.latestSizeBytes, "bytes"),
                                detail: "Before deduplication and compression",
                            },
                        ]}
                    />
                </DetailSection>
                <DetailSection
                    icon={Layers}
                    title="Snapshots"
                    actions={
                        group.snapshotCount > 12 &&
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
                    {query.isPending && <LoadingState label="Loading snapshots…" />}
                    {query.isError && rows.length === 0 && (
                        <ErrorNotice error={query.error} />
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
                            <p className="text-sm text-primary-400">
                                No snapshots are available for this backup group.
                            </p>
                        )
                    )}
                </DetailSection>
            </div>
        </Modal>
    );
}
