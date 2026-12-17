import {
    type HistoryRange,
    historyRanges,
    type InfrastructureHost,
} from "@homelab/contracts/infrastructure";
import {
    EmptyState,
    ErrorNotice,
    Inspector,
    LoadingState,
    SectionPanel,
    TimeRangeSelect,
} from "@homelab/ui";
import { useQueries } from "@tanstack/react-query";
import { Server } from "lucide-react";
import { lazy, Suspense, useState } from "react";

import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { hostHistoryOptions } from "../infrastructure/hostHistoryOptions";
import { HostShelf } from "../infrastructure/HostShelf";
import { ObservationBadge } from "../operations/ObservationBadge";
import { resourceLabel } from "../operations/resourceLabel";
import { compareCpu } from "./compareCpu";
import { PhysicalHostHistory } from "./PhysicalHostHistory";
import type { OverviewReadings } from "./useOverviewReadings";

const HostDetails = lazy(async () => {
    const module = await import("../infrastructure/HostDetails");
    return { default: module.HostDetails };
});

/**
 * Summarize monitoring without adding host and guest allocations or shared storage together.
 * @returns Physical host readings and CPU history from the same inventory as the summary.
 */
export function InfrastructureHealth({
    infra,
}: {
    readonly infra: OverviewReadings["infra"];
}) {
    const { query, inventory, stale, configured } = infra;
    const hosts =
        inventory?.hosts.filter((host) => host.kind === "node" || host.kind === "host") ??
        [];
    const [range, setRange] = useState<HistoryRange>("6h");
    const histories = useQueries({
        queries: configured
            ? hosts.map(({ id }) => hostHistoryOptions(id, range, null, null))
            : [],
    });
    const plots = compareCpu(
        histories.map((result) => result.data),
        range
    );
    const [selected, setSelected] = useInspectorSelection<InfrastructureHost>();
    const close = () => setSelected(undefined);
    return (
        <SectionPanel
            icon={Server}
            title="Physical hosts"
            actions={
                histories.length > 0 && (
                    <div className="flex @max-[18rem]/section-header:[&>button>svg:first-child]:hidden">
                        <TimeRangeSelect
                            ranges={historyRanges}
                            value={range}
                            onChange={setRange}
                        />
                    </div>
                )
            }
            badge={
                !query.isPending && (
                    <ObservationBadge
                        unconfiguredLabel="Metrics not configured"
                        configured={configured}
                        available={Boolean(inventory)}
                        stale={stale}
                    />
                )
            }
        >
            {query.isPending && <LoadingState label="Loading infrastructure…" />}
            {query.isError && <ErrorNotice error={query.error} />}
            {hosts.length > 0 && (
                <HostShelf
                    filesystems={inventory?.filesystems ?? []}
                    hosts={hosts}
                    stale={stale}
                    onSelect={setSelected}
                    history={(host, index) => {
                        const result = histories[index];
                        const plot = plots[index];
                        return (
                            result &&
                            plot && (
                                <PhysicalHostHistory
                                    host={host}
                                    range={range}
                                    plot={plot}
                                    query={result}
                                />
                            )
                        );
                    }}
                />
            )}
            {selected && (
                <Suspense
                    fallback={
                        <Inspector
                            title={resourceLabel(selected.name)}
                            icon={Server}
                            onClose={close}
                        >
                            <LoadingState label="Loading host details…" />
                        </Inspector>
                    }
                >
                    <HostDetails
                        selected={selected}
                        key={selected.id}
                        stale={stale}
                        inventory={inventory}
                        onClose={close}
                    />
                </Suspense>
            )}
            {!query.isPending && !query.isError && !inventory && (
                <EmptyState message="No infrastructure observation is available." />
            )}
            {inventory && hosts.length === 0 && (
                <EmptyState message="No physical hosts reported." />
            )}
        </SectionPanel>
    );
}
