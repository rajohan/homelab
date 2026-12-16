import type { ServiceMetric } from "@homelab/contracts/infrastructure";
import { DetailSection, EmptyState, Inspector } from "@homelab/ui";
import { Activity, History } from "lucide-react";

import { resourceLabel } from "../operations/resourceLabel";
import { AvailabilityReadings } from "./AvailabilityReadings";
import { ResourceStatus } from "./ResourceStatus";

/** Display one service check from the directory or a related record.
 * @param props - Current reading, freshness and return action.
 * @returns The selected service's availability history.
 */
export function ServiceDetails({
    current,
    stale,
    onClose,
}: {
    readonly current: ServiceMetric | undefined;
    readonly stale: boolean;
    readonly onClose: () => void;
}) {
    return (
        <Inspector
            compactTitle="Check"
            title={resourceLabel(current?.name) || "Service check"}
            icon={Activity}
            titleAccessory={
                current && <ResourceStatus state={stale ? "unknown" : current.state} />
            }
            description={resourceLabel(current?.host)}
            returnTo="service checks"
            onClose={onClose}
        >
            {current ? (
                <DetailSection title="Availability" icon={History} framed={false}>
                    <AvailabilityReadings kind="service" id={current.id} />
                </DetailSection>
            ) : (
                <EmptyState message="This check is no longer in the inventory." />
            )}
        </Inspector>
    );
}
