import type { ServiceMetric } from "@homelab/contracts/infrastructure";
import {
    EmptyState,
    FeedRow,
    FilterBar,
    ScrollList,
    SearchInput,
    SectionPanel,
    Select,
    SortControl,
    useInventorySort,
} from "@homelab/ui";
import { Activity } from "lucide-react";
import { useState } from "react";

import { resourceLabel } from "../operations/resourceLabel";
import { ResourceStatus } from "./ResourceStatus";
import { ServiceDetails } from "./ServiceDetails";
import { useInfrastructureSelection } from "./useInfrastructureSelection";

/**
 * Distinguish end-to-end probes, native services and telemetry collection health.
 * @returns A bounded service list with explicit check categories.
 */
export function ServiceInventory({
    services,
    stale,
}: {
    readonly stale: boolean;
    readonly services: readonly ServiceMetric[];
}) {
    const selection = useInfrastructureSelection("check");
    const current = services.find((service) => service.id === selection.id);
    const [kind, setKind] = useState<string>(current?.kind ?? "probe");
    const [search, setSearch] = useState("");
    const checks = services.filter((row) => row.kind === kind);
    const matching = checks.filter((row) =>
        `${resourceLabel(row.name)} ${resourceLabel(row.host)}`
            .toLowerCase()
            .includes(search.toLowerCase())
    );
    const { ordered, control } = useInventorySort(matching, [
        { label: "Check", value: (row) => row.name },
        { label: "Host / component", value: (row) => row.host },
        { label: "Status", value: (row) => (stale ? null : row.state) },
    ]);
    return (
        <SectionPanel
            icon={Activity}
            title="Service checks"
            order={
                matching.length > 1 && <SortControl label="service checks" {...control} />
            }
        >
            <FilterBar
                search={
                    (checks.length > 1 || search) && (
                        <SearchInput
                            value={search}
                            onChange={setSearch}
                            label="Search service checks"
                            placeholder="Find a check or host…"
                        />
                    )
                }
            >
                <Select
                    className="first:col-span-full @min-[30rem]/filters:first:max-w-60"
                    label="Check type"
                    value={kind}
                    onChange={(value) => {
                        setKind(value);
                        setSearch("");
                    }}
                    options={[
                        { value: "probe", label: "End-to-end probes" },
                        { value: "service", label: "Native services" },
                        { value: "exporter", label: "Metrics exporters" },
                    ]}
                />
            </FilterBar>
            {kind === "exporter" && (
                <p className="text-sm text-primary-400">
                    Exporter reachability is separate from application health and
                    end-to-end checks.
                </p>
            )}
            {ordered.length > 0 ? (
                <ScrollList
                    label="Service check results"
                    triggerPrefix="inspect-check"
                    rows={ordered}
                    getKey={(row) => row.id}
                    framed
                    renderItem={(row) => (
                        <FeedRow
                            render={(props) => (
                                <button
                                    {...props}
                                    type="button"
                                    id={"inspect-check-" + row.id}
                                    onClick={() => selection.select(row.id)}
                                />
                            )}
                            icon={<Activity className="text-accent-300" />}
                            status={
                                <ResourceStatus state={stale ? "unknown" : row.state} />
                            }
                            detail={
                                <span className="text-xs text-primary-400">
                                    {resourceLabel(row.host)}
                                </span>
                            }
                        >
                            <span className="font-medium">{resourceLabel(row.name)}</span>
                        </FeedRow>
                    )}
                />
            ) : (
                <EmptyState
                    message={
                        search
                            ? "No matching checks."
                            : "No checks reported in this category."
                    }
                />
            )}
            {selection.id && (
                <ServiceDetails
                    key={selection.id}
                    current={current}
                    stale={stale}
                    onClose={selection.close}
                />
            )}
        </SectionPanel>
    );
}
