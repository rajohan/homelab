import type { InfrastructureHost } from "@homelab/contracts/infrastructure";
import { EmptyState, ErrorNotice, LoadingState, SectionPanel } from "@homelab/ui";
import { Server } from "lucide-react";
import { lazy, Suspense } from "react";

import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { HostShelf } from "../infrastructure/HostShelf";
import { ObservationBadge } from "../operations/ObservationBadge";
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
    const [selected, setSelected] = useInspectorSelection<InfrastructureHost>();
    return (
        <SectionPanel
            icon={Server}
            title="Physical hosts"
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
                <div
                    className={
                        configured
                            ? "overview-split:grid-cols-[1fr_1px_1fr] overview-split:gap-x-3 grid min-w-0 gap-y-4"
                            : "min-w-0"
                    }
                >
                    <HostShelf
                        filesystems={inventory?.filesystems ?? []}
                        hosts={hosts}
                        stale={stale}
                        onSelect={setSelected}
                    />
                    {configured && (
                        <>
                            <div
                                aria-hidden="true"
                                className="overview-split:h-auto h-px bg-primary-700"
                            />
                            <PhysicalHostHistory hosts={hosts} />
                        </>
                    )}
                </div>
            )}
            {selected && (
                <Suspense fallback={<LoadingState label="Loading host details…" />}>
                    <HostDetails
                        selected={selected}
                        key={selected.id}
                        stale={stale}
                        inventory={inventory}
                        onClose={() => setSelected(undefined)}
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
