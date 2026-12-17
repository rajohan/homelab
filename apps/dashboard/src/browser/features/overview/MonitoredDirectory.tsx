import { EmptyState, GroupedDirectory, LoadingState, Notice } from "@homelab/ui";
import { useNavigate } from "@tanstack/react-router";
import { useContext } from "react";

import { type Detail, detailLocation, OpenDetail } from "../../layout/detailLink";
import { MonitoredApplicationDirectory } from "../infrastructure/MonitoredApplicationDirectory";
import { resourceStateLabels } from "../infrastructure/resourceStateLabels";
import { ResourceStatus } from "../infrastructure/ResourceStatus";
import { inventorySearch, type InventorySection } from "../operations/inventoryLocation";
import { resourceLabel } from "../operations/resourceLabel";
import type { OverviewReadings } from "./useOverviewReadings";

const hostGroups = {
    node: "Physical hosts",
    host: "Physical hosts",
    vm: "Virtual machines",
    container: "Containers",
};

/** Browse the observations counted by one Overview meter, with a nested detail per entry.
 * @param props - The selected meter and the same inventory snapshot as Overview.
 * @returns A grouped directory or an explicit loading, stale or empty state.
 */
export function MonitoredDirectory({
    readings: { infra },
    section,
}: {
    readonly readings: OverviewReadings;
    readonly section: InventorySection;
}) {
    const { inventory, query, stale } = infra;
    const open = useContext(OpenDetail);
    const navigate = useNavigate();
    function inspect({ id }: { id: string }) {
        const detail: Detail = {
            kind: "inventory",
            section,
            search: inventorySearch(section, id),
        };
        if (open) open(detail);
        else void navigate(detailLocation(detail));
    }
    if (query.isPending) return <LoadingState label="Loading inventory…" />;
    if (!inventory)
        return <EmptyState message="No infrastructure observation is available." />;
    const checks = inventory.services.filter((check) => check.kind === "probe");
    const hosts = inventory.hosts;
    const apps = inventory.applications;
    return (
        <div className="min-w-0 space-y-3">
            {stale && (
                <Notice tone="warning">Showing the last available inventory.</Notice>
            )}
            {section === "applications" &&
                (apps.length > 0 ? (
                    <MonitoredApplicationDirectory
                        applications={apps}
                        stale={stale}
                        onSelect={inspect}
                    />
                ) : (
                    <EmptyState message="No applications reported." />
                ))}
            {section === "hosts" &&
                (hosts.length > 0 ? (
                    <GroupedDirectory
                        items={hosts}
                        group={(host) => hostGroups[host.kind]}
                        groupOrder={["Physical hosts", "Virtual machines", "Containers"]}
                        groupLabel={resourceLabel}
                        getKey={(host) => host.id}
                        name={(host) => resourceLabel(host.name)}
                        detail={(host) =>
                            [resourceLabel(host.node), host.guestId]
                                .filter(
                                    (part) => part && part !== resourceLabel(host.name)
                                )
                                .join(" · ") ||
                            resourceStateLabels[stale ? "unknown" : host.state]
                        }
                        status={(host) => (
                            <ResourceStatus
                                marker
                                state={stale ? "unknown" : host.state}
                            />
                        )}
                        onSelect={inspect}
                    />
                ) : (
                    <EmptyState message="No hosts or guests reported." />
                ))}
            {section === "services" &&
                (checks.length > 0 ? (
                    <GroupedDirectory
                        items={checks}
                        group={(check) =>
                            resourceStateLabels[stale ? "unknown" : check.state]
                        }
                        groupOrder={[
                            resourceStateLabels.unhealthy,
                            resourceStateLabels.unknown,
                            resourceStateLabels.stopped,
                            resourceStateLabels.healthy,
                        ]}
                        groupLabel={resourceLabel}
                        getKey={(check) => check.id}
                        name={(check) => resourceLabel(check.name)}
                        detail={(check) => resourceLabel(check.host)}
                        status={(check) => (
                            <ResourceStatus
                                marker
                                state={stale ? "unknown" : check.state}
                            />
                        )}
                        onSelect={inspect}
                    />
                ) : (
                    <EmptyState message="No service checks reported." />
                ))}
        </div>
    );
}
