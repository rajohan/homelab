import { DetailFacts, EmptyState, QueryStatus } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { ListChecks } from "lucide-react";

import type { BackupTarget } from "./backupTargets";
import { recoveryPriority, recoveryQuery } from "./recovery";
import { RecoveryItem } from "./RecoveryItem";

/** Cover expected backup groups even when monitoring has not returned a copy.
 * @param props - Current inventory rows and the route's existing selection handler.
 * @returns Recovery evidence ordered by the next check needing attention. */
export function RecoveryPanel({
    targets,
    onSelect,
}: {
    readonly targets: readonly BackupTarget[];
    readonly onSelect: (row: BackupTarget) => void;
}) {
    const query = useQuery(recoveryQuery);
    const rows = query.isError
        ? []
        : (query.data ?? []).toSorted(
              (a, b) =>
                  recoveryPriority(a).rank - recoveryPriority(b).rank ||
                  (a.host ?? a.group).localeCompare(b.host ?? b.group)
          );
    return (
        <div className="space-y-4">
            <QueryStatus
                query={query}
                label="Checking recovery evidence…"
                source="Recovery readiness"
            />
            {query.isSuccess && rows.length === 0 && (
                <EmptyState title="No monitored recovery groups" icon={ListChecks} />
            )}
            {rows.length > 0 && (
                <>
                    <DetailFacts
                        layout="row"
                        items={[
                            {
                                label: "Latest copy verified",
                                value: rows.some((row) => row.catalogCurrent)
                                    ? `${rows.filter((row) => row.catalogCurrent && row.verification === "verified").length} of ${rows.length}`
                                    : "Catalog unavailable",
                            },
                            {
                                label: "Restore drill recorded",
                                value: `${rows.filter((row) => row.exercise).length} of ${rows.length}`,
                            },
                        ]}
                    />
                    <div className="grid min-w-0 gap-2">
                        {rows.map((row) => {
                            const target = targets.find(
                                (t) =>
                                    t.task?.id === row.taskId ||
                                    (!!row.groupId && t.group?.id === row.groupId)
                            );
                            return (
                                <RecoveryItem
                                    key={row.taskId}
                                    row={row}
                                    onOpen={target ? () => onSelect(target) : undefined}
                                />
                            );
                        })}
                    </div>
                </>
            )}
        </div>
    );
}
