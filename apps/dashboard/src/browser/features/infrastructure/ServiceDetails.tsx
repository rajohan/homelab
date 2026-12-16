import type { ServiceMetric } from "@homelab/contracts/infrastructure";
import { DetailSection, EmptyState, Inspector, Notice, Timestamp } from "@homelab/ui";
import { Activity, History } from "lucide-react";

import { resourceLabel } from "../operations/resourceLabel";
import { AskMira } from "../operator/AskMira";
import { AvailabilityReadings } from "./AvailabilityReadings";
import { ProbeReadings } from "./ProbeReadings";
import { ResourceStatus } from "./ResourceStatus";
import { checkReason, checkTypes, currentProbe } from "./serviceChecks";

/**
 * Inspect the last observation independently of a check's historical availability.
 * @param props - The selected check in the current inventory and the originating view's return action.
 * @returns An inspector shared by the directory, Overview and linked incidents.
 */
export function ServiceDetails({
    current,
    stale,
    capturedAt,
    onClose,
}: {
    readonly current: ServiceMetric | undefined;
    readonly stale: boolean;
    readonly capturedAt: string;
    readonly onClose: () => void;
}) {
    const type = checkTypes[current?.kind ?? "all"];
    const reason = current && !stale ? checkReason(current) : null;
    const probe = currentProbe(current, stale);
    return (
        <Inspector
            navigation={
                current && (
                    <AskMira
                        subject={{
                            kind: "service check",
                            id: current.id,
                            name: current.name,
                            host: current.host,
                            at: capturedAt,
                            status: stale ? "unknown" : current.state,
                        }}
                    />
                )
            }
            compactTitle="Check"
            title={resourceLabel(current?.name) || "Service check"}
            icon={type.icon}
            titleAccessory={
                current && <ResourceStatus state={stale ? "unknown" : current.state} />
            }
            description={[resourceLabel(current?.host), type.name]
                .filter(Boolean)
                .join(" · ")}
            returnTo="service checks"
            onClose={onClose}
        >
            {current ? (
                <div className="space-y-5">
                    <DetailSection icon={Activity} title="Last observation">
                        {stale && (
                            <Notice tone="warning">Current readings unavailable</Notice>
                        )}
                        {reason && (
                            <Notice
                                tone={
                                    current.state === "unhealthy" ? "danger" : "warning"
                                }
                                urgent={false}
                            >
                                {reason}
                            </Notice>
                        )}
                        {probe && (
                            <ProbeReadings
                                detailed
                                probe={probe}
                                capturedAt={capturedAt}
                            />
                        )}
                        <p className="flex flex-wrap justify-between gap-2 text-xs text-primary-400">
                            <span>Inventory captured</span>
                            <Timestamp value={capturedAt} />
                        </p>
                    </DetailSection>
                    <DetailSection title="Availability" icon={History} framed={false}>
                        <AvailabilityReadings
                            breakdown="list"
                            kind="service"
                            id={current.id}
                        />
                    </DetailSection>
                </div>
            ) : (
                <EmptyState message="This check is no longer in the inventory." />
            )}
        </Inspector>
    );
}
