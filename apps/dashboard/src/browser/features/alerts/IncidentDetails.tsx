import type { Incident } from "@homelab/contracts/alerts";
import { DetailFacts, DetailSection, Inspector, Timestamp } from "@homelab/ui";
import { BellRing, Radio } from "lucide-react";

import { resourceLabel } from "../operations/resourceLabel";
import { IncidentStatus } from "./IncidentStatus";
import { incidentTitle } from "./incidentTitle";

/**
 * Display monitoring-owned incident state without controls that could silence or resolve it.
 * @returns Read-only timing and affected-resource information.
 */
export function IncidentDetails({
    incident,
    unavailable,
    onClose,
}: {
    readonly incident: Incident;
    readonly unavailable: boolean;
    readonly onClose: () => void;
}) {
    const unresolved = unavailable ? "Unknown" : "Not resolved";
    return (
        <Inspector
            compactTitle="Incident"
            title={incidentTitle(incident.name)}
            icon={Radio}
            onClose={onClose}
            titleAccessory={
                <IncidentStatus incident={incident} unavailable={unavailable} />
            }
        >
            <DetailSection icon={BellRing} title="Incident details">
                <DetailFacts
                    items={[
                        { label: "Rule", value: incident.name },
                        {
                            label: "Host",
                            value: resourceLabel(incident.host) || "Not reported",
                        },
                        {
                            label: "Service",
                            value: resourceLabel(incident.service) || "Not reported",
                        },
                        {
                            label: "Started",
                            value: <Timestamp value={incident.startedAt} />,
                        },
                        {
                            label: "Resolved",
                            value: incident.resolvedAt ? (
                                <Timestamp value={incident.resolvedAt} />
                            ) : (
                                unresolved
                            ),
                        },
                    ]}
                />
            </DetailSection>
        </Inspector>
    );
}
