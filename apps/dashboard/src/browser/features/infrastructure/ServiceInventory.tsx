import type { ServiceMetric } from "@homelab/contracts/infrastructure";
import {
    EmptyState,
    ScrollList,
    SearchInput,
    Select,
    SortControl,
    useInventorySort,
} from "@homelab/ui";
import {
    Activity,
    CircleCheck,
    CircleHelp,
    ListChecks,
    TriangleAlert,
} from "lucide-react";
import { useState } from "react";

import { InventoryFilters } from "../operations/InventoryFilters";
import { InventoryToolbar } from "../operations/InventoryToolbar";
import { resourceLabel } from "../operations/resourceLabel";
import { ProbeReadings } from "./ProbeReadings";
import { ResourceEntry } from "./ResourceEntry";
import { ResourceStatus } from "./ResourceStatus";
import { checkOrder, checkReason, checkTypes, currentProbe } from "./serviceChecks";
import { ServiceDetails } from "./ServiceDetails";
import { useInfrastructureSelection } from "./useInfrastructureSelection";

type Scope = "all" | "healthy" | "inactive" | "unknown";

/**
 * Distinguish a failed target from an unreachable collector or an inactive system service.
 * @param props - Checks and the capture time of one monitoring inventory.
 * @returns A virtualized, filterable directory and a single deep-linked inspector.
 */
export function ServiceInventory({
    services,
    stale,
    capturedAt,
}: {
    readonly stale: boolean;
    readonly services: readonly ServiceMetric[];
    readonly capturedAt: string;
}) {
    const selection = useInfrastructureSelection("check");
    const current = services.find((row) => row.id === selection.id);
    const [kind, setKind] = useState<keyof typeof checkTypes>(
        current?.kind ?? (services.some((row) => row.kind === "probe") ? "probe" : "all")
    );
    const [scope, setScope] = useState<Scope>("all");
    const [search, setSearch] = useState("");
    const term = search.trim().toLowerCase();
    const state = (row: ServiceMetric) => (stale ? "unknown" : row.state);
    const includeProbes = kind === "probe" || kind === "all";
    const results = services.filter((row) =>
        [
            row.name,
            row.host,
            checkTypes[row.kind].name,
            !stale && row.probe?.httpStatus ? "HTTP " + row.probe.httpStatus : "",
            !stale && checkReason(row),
        ]
            .filter(Boolean)
            .join(" ")
            .toLowerCase()
            .includes(term)
    );
    const all = results.filter((row) => kind === "all" || kind === row.kind);
    const scopes = {
        all,
        healthy: all.filter((row) => state(row) === "healthy"),
        unknown: all.filter((row) => state(row) === "unknown"),
        inactive: all.filter(
            (row) => state(row) === "unhealthy" || state(row) === "stopped"
        ),
    };
    const { ordered, control } = useInventorySort(scopes[scope], [
        {
            label: "Status",
            value: (row) => [checkOrder[state(row)], row.name, row.host].join(" / "),
        },
        { label: "Check", value: (row) => row.name },
        { label: "Host / component", value: (row) => row.host },
        ...(includeProbes && !stale
            ? [
                  {
                      label: "Duration",
                      value: (row: ServiceMetric) => row.probe?.durationSeconds,
                  },
                  {
                      label: "HTTP status",
                      value: (row: ServiceMetric) => row.probe?.httpStatus,
                  },
                  {
                      label: "Certificate expiry",
                      value: (row: ServiceMetric) => row.probe?.certificateExpiresAt,
                  },
              ]
            : []),
    ]);
    const inactive = {
        all: "Not up",
        probe: "Failed",
        service: "Stopped",
        exporter: "Failed",
    }[kind];
    return (
        <>
            <InventoryToolbar
                title="Service checks"
                icon={Activity}
                order={<SortControl label="service checks" {...control} />}
                filter={
                    <Select
                        label="Check type"
                        value={kind}
                        onChange={(value) => {
                            setKind(value);
                            setScope("all");
                        }}
                        options={(["all", "probe", "service", "exporter"] as const).map(
                            (value) => ({
                                value,
                                label:
                                    checkTypes[value].label +
                                    " · " +
                                    (value === "all"
                                        ? results.length
                                        : results.filter((row) => row.kind === value)
                                              .length),
                            })
                        )}
                    />
                }
                search={
                    <SearchInput
                        label="Search service checks"
                        placeholder={
                            includeProbes ? "Check, host or HTTP…" : "Check or host…"
                        }
                        value={search}
                        onChange={setSearch}
                    />
                }
            >
                <InventoryFilters<Scope>
                    label="Check results"
                    value={scope}
                    onChange={setScope}
                    items={[
                        {
                            id: "all",
                            label: "All results",
                            icon: ListChecks,
                            count: all.length,
                        },
                        {
                            id: "healthy",
                            label: "Healthy",
                            icon: CircleCheck,
                            count: scopes.healthy.length,
                            tone: "positive",
                        },
                        {
                            id: "inactive",
                            label: inactive,
                            icon: TriangleAlert,
                            count: scopes.inactive.length,
                            tone: kind === "service" ? "normal" : "danger",
                        },
                        {
                            id: "unknown",
                            label: "Unknown",
                            icon: CircleHelp,
                            count: scopes.unknown.length,
                            tone: "warning",
                        },
                    ]}
                />
                {kind === "exporter" && (
                    <p className="text-xs text-primary-400">
                        Exporter reachability is separate from application health and
                        end-to-end checks.
                    </p>
                )}
            </InventoryToolbar>
            {ordered.length > 0 ? (
                <div className="check-directory">
                    <ScrollList
                        label="Service check results"
                        triggerPrefix="inspect-check"
                        rows={ordered}
                        getKey={(row) => row.id}
                        itemClassName="border-t border-white/9 pb-0 [&:nth-child(2)]:border-0"
                        renderItem={(row) => {
                            const type = checkTypes[row.kind];
                            const reason = stale ? null : checkReason(row);
                            const probe = currentProbe(row, stale);
                            return (
                                <ResourceEntry
                                    id={"inspect-check-" + row.id}
                                    name={resourceLabel(row.name)}
                                    icon={type.icon}
                                    context={resourceLabel(row.host)}
                                    detail={[
                                        resourceLabel(row.host),
                                        kind === "all" && type.name,
                                        reason,
                                    ]
                                        .filter(Boolean)
                                        .join(" · ")}
                                    status={<ResourceStatus state={state(row)} />}
                                    onSelect={() => selection.select(row.id)}
                                >
                                    {probe && (
                                        <ProbeReadings
                                            probe={probe}
                                            capturedAt={capturedAt}
                                        />
                                    )}
                                </ResourceEntry>
                            );
                        }}
                    />
                </div>
            ) : (
                <div className="p-4 sm:p-5">
                    <EmptyState
                        icon={Activity}
                        title={
                            term || scope !== "all"
                                ? "No matching checks"
                                : "No checks reported in this category"
                        }
                    />
                </div>
            )}
            {selection.id && (
                <ServiceDetails
                    key={selection.id}
                    current={current}
                    capturedAt={capturedAt}
                    stale={stale}
                    onClose={selection.close}
                />
            )}
        </>
    );
}
