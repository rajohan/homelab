import type { ApplicationMetric } from "@homelab/contracts/infrastructure";
import { EmptyState, LoadingState, Notice } from "@homelab/ui";

import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { ApplicationDetails } from "../infrastructure/ApplicationDetails";
import { MonitoredApplicationDirectory } from "../infrastructure/MonitoredApplicationDirectory";
import type { OverviewReadings } from "./useOverviewReadings";

/** Browse all observed applications by their reported project and inspect a real application in place.
 * @returns Project groups with source freshness and application details.
 */
export function MonitoredDirectory({
    readings: r,
}: {
    readonly readings: OverviewReadings;
}) {
    const [selected, setSelected] = useInspectorSelection<ApplicationMetric>();
    const all = r.infra.inventory?.applications ?? [];
    const loading = r.infra.query.isPending;
    return (
        <div className="min-w-0 space-y-3">
            {!loading && !r.inventory && (
                <Notice tone="warning">Current application health unavailable.</Notice>
            )}
            {loading && <LoadingState label="Loading applications…" />}
            {all.length > 0 && (
                <MonitoredApplicationDirectory
                    applications={all}
                    stale={r.infra.stale}
                    onSelect={setSelected}
                />
            )}
            {!loading && all.length === 0 && (
                <EmptyState
                    message={
                        r.inventory
                            ? "No applications reported."
                            : "No application data available."
                    }
                />
            )}
            {selected && (
                <ApplicationDetails
                    key={selected.id}
                    application={selected}
                    applications={all}
                    capturedAt={r.infra.inventory?.capturedAt}
                    cores={
                        r.infra.inventory?.hosts.find(
                            (host) => host.host === selected.host
                        )?.cores ?? null
                    }
                    stale={r.infra.stale}
                    onClose={() => setSelected(undefined)}
                />
            )}
        </div>
    );
}
