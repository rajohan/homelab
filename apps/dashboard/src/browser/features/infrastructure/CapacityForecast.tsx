import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { EmptyState, QueryStatus, SearchInput, Select, Timestamp } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Archive, Database, HardDrive, Layers } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { CapacityReading } from "./CapacityReading";

type Contract = ToolContracts["ops_infrastructure_capacity"];
export type CapacityGroup = Contract["input"]["group"];
export type CapacityResource = Contract["unpagedOutput"]["resources"][number];

const sources = {
    pools: { label: "Storage pools", icon: Layers },
    filesystems: { label: "Filesystems", icon: HardDrive },
    databases: { label: "Database sizes", icon: Database },
    dumps: { label: "Database backups", icon: Archive },
} as const;
const notes = {
    databases:
        "Databases share disk space. Check the DB filesystem for remaining capacity.",
    dumps: "Both the individual files and the complete set must fit. One file over its limit stops a new backup.",
    pools: "Pools can share space. PBS estimates include the effects of pruning and garbage collection.",
    filesystems: "Estimates use available space, excluding reserved blocks.",
};
const groups: readonly CapacityGroup[] = ["pools", "filesystems", "databases", "dumps"];

function rank({ current, trend }: CapacityResource) {
    if (!current) return Number.POSITIVE_INFINITY;
    if (current.available === 0) return 0;
    return trend.daysToLimit ?? 366;
}

/** Read a single group on demand. Pool details share the same query as the full list.
 * @param props - Optional inventory identity, or a restricted set of backup categories.
 * @returns Current capacity and daily history, sorted by the earliest projected limit.
 */
export function CapacityForecast({
    poolId,
    backups = false,
}: {
    readonly poolId?: string;
    readonly backups?: boolean;
}) {
    const [group, setGroup] = useState<CapacityGroup>("pools");
    const [search, setSearch] = useState("");
    const query = useQuery({
        queryKey: ["operations", "infrastructure", "capacity", group],
        queryFn: ({ signal }) => api.infrastructure.capacity.query({ group }, { signal }),
        staleTime: 30_000,
        refetchInterval: 60_000,
        retry: false,
    });
    const data = query.isError ? undefined : query.data;
    const { icon: Icon } = sources[group];
    const matching =
        data?.resources.filter((r) => {
            if (poolId) return r.id === poolId;
            if (backups && group === "pools") return r.detail.toLowerCase() === "pbs";
            return true;
        }) ?? [];
    const filter = search.trim().toLowerCase();
    const empty =
        backups && group === "pools"
            ? "No PBS storage reported by Proxmox."
            : "No measurements reported for this selection.";
    const rows = matching
        .filter((r) =>
            [r.host, r.name, r.name.replaceAll("_", " "), r.detail]
                .join(" ")
                .toLowerCase()
                .includes(filter)
        )
        .toSorted(
            (a, b) =>
                rank(a) - rank(b) ||
                (b.trend.bytesPerDay ?? 0) - (a.trend.bytesPerDay ?? 0) ||
                a.name.localeCompare(b.name)
        );
    return (
        <div className="space-y-4">
            {!poolId && (
                <div className="@container/forecast grid gap-2">
                    <div className="grid gap-2 @min-[28rem]/forecast:has-[input]:grid-cols-2">
                        <Select<CapacityGroup>
                            label="Capacity source"
                            value={group}
                            icon={Icon}
                            options={groups
                                .filter(
                                    (key) =>
                                        !backups || key === "pools" || key === "dumps"
                                )
                                .map((key) => ({
                                    value: key,
                                    label:
                                        backups && key === "pools"
                                            ? "PBS storage"
                                            : sources[key].label,
                                }))}
                            onChange={(next) => {
                                setGroup(next);
                                setSearch("");
                            }}
                        />
                        {(matching.length > 5 || search) && (
                            <SearchInput
                                label="Find capacity measurements"
                                placeholder="Name, device or host…"
                                value={search}
                                onChange={setSearch}
                            />
                        )}
                    </div>
                </div>
            )}
            <QueryStatus
                query={query}
                label="Reading daily measurements…"
                source="Capacity history"
            />
            {data &&
                (rows.length === 0 ? (
                    <EmptyState
                        icon={Icon}
                        message={filter ? "No matching resources." : empty}
                    />
                ) : (
                    <>
                        {!poolId && (
                            <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 text-xs text-primary-400">
                                <span>28 days · sampled daily</span>
                                <Timestamp value={data.capturedAt} />
                            </div>
                        )}
                        <div className="space-y-3">
                            {rows.map((row) => (
                                <CapacityReading
                                    key={group + ":" + row.id}
                                    item={row}
                                    at={data.capturedAt}
                                    group={group}
                                    inline={!!poolId}
                                />
                            ))}
                        </div>
                        {!poolId && (
                            <p className="text-xs leading-5 text-primary-400">
                                {notes[group]}
                            </p>
                        )}
                    </>
                ))}
        </div>
    );
}
