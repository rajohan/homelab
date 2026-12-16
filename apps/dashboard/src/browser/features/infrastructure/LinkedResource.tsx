import { EmptyState, Inspector, QueryStatus } from "@homelab/ui";

import type { inventorySearch } from "../operations/inventoryLocation";
import { ApplicationDetails } from "./ApplicationDetails";
import { HostDetails } from "./HostDetails";
import { ServiceDetails } from "./ServiceDetails";
import { useInfrastructure } from "./useInfrastructure";

/** Show the requested inventory item using the same observations as Infrastructure.
 * @param props - Typed inventory identifier and return action.
 * @returns Current details or the explicit unavailable state if the item disappeared.
 */
export function LinkedResource({
    search,
    onClose,
}: {
    readonly search: ReturnType<typeof inventorySearch>;
    readonly onClose: () => void;
}) {
    const { inventory, stale, query } = useInfrastructure();
    if (inventory) {
        if (search.check)
            return (
                <ServiceDetails
                    capturedAt={inventory.capturedAt}
                    current={inventory.services.find((row) => row.id === search.check)}
                    stale={stale}
                    onClose={onClose}
                />
            );
        if (search.host) {
            const host = inventory.hosts.find((row) => row.id === search.host);
            if (host)
                return (
                    <HostDetails
                        selected={host}
                        inventory={inventory}
                        stale={stale}
                        onClose={onClose}
                    />
                );
        }
        if (search.application) {
            const application = inventory.applications.find(
                (row) => "metric:" + row.id === search.application
            );
            if (application)
                return (
                    <ApplicationDetails
                        application={application}
                        applications={inventory.applications}
                        capturedAt={inventory.capturedAt}
                        cores={
                            inventory.hosts.find((row) => row.host === application.host)
                                ?.cores ?? null
                        }
                        stale={stale}
                        onClose={onClose}
                    />
                );
        }
    }
    return (
        <Inspector title="Resource details" onClose={onClose}>
            <QueryStatus query={query} label="Loading inventory…" />
            {query.isSuccess && (
                <EmptyState message="This resource is no longer available." />
            )}
        </Inspector>
    );
}
