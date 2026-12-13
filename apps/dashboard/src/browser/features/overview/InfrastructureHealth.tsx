import type { InfrastructureHost } from "@homelab/contracts/infrastructure";
import { ErrorNotice, LoadingState, SectionPanel } from "@homelab/ui";
import { Server } from "lucide-react";
import { useState } from "react";

import { HostDetails } from "../infrastructure/HostDetails";
import { HostShelf } from "../infrastructure/HostShelf";
import { ObservationBadge } from "../operations/ObservationBadge";
import { PhysicalHostHistory } from "./PhysicalHostHistory";
import type { OverviewReadings } from "./useOverviewReadings";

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
    const [selected, setSelected] = useState<InfrastructureHost>();
    return (
        <SectionPanel
            icon={Server}
            title="Physical hosts"
            badge={
                <ObservationBadge
                    unconfiguredLabel="Metrics not configured"
                    configured={configured}
                    available={Boolean(inventory)}
                    stale={stale}
                />
            }
        >
            {query.isPending && <LoadingState label="Loading infrastructure…" />}
            {query.isError && <ErrorNotice error={query.error} />}
            {hosts.length > 0 && (
                <div
                    className={
                        configured
                            ? "grid min-w-0 @min-[53rem]/overview:grid-cols-[minmax(0,1fr)_minmax(0,1.2fr)]"
                            : "min-w-0"
                    }
                >
                    <HostShelf
                        compact
                        filesystems={inventory?.filesystems ?? []}
                        hosts={hosts}
                        stale={stale}
                        onSelect={setSelected}
                    />
                    {configured && <PhysicalHostHistory hosts={hosts} />}
                </div>
            )}
            {selected && (
                <HostDetails
                    selected={selected}
                    key={selected.id}
                    stale={stale}
                    inventory={inventory}
                    onClose={() => setSelected(undefined)}
                />
            )}
            {!query.isPending && !query.isError && !inventory && (
                <p className="text-sm text-primary-400">
                    No infrastructure observation is available.
                </p>
            )}
            {inventory && hosts.length === 0 && (
                <p className="text-sm text-primary-400">No physical hosts reported.</p>
            )}
        </SectionPanel>
    );
}
