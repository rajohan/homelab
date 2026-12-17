import type { Incident } from "@homelab/contracts/alerts";
import {
    DetailFacts,
    DetailSection,
    formatMetric,
    Inspector,
    Timestamp,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Activity, BellRing, Radio } from "lucide-react";

import { resourceLabel } from "../operations/resourceLabel";
import { useExpired } from "../operations/useExpired";
import { AskMira } from "../operator/AskMira";
import { monitoringRules } from "./incidentQueries";
import { IncidentStatus } from "./IncidentStatus";
import { incidentTitle } from "./incidentTitle";
import { RuleStatus } from "./RuleStatus";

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
    const rules = useQuery(monitoringRules);
    const matches = rules.data?.inventory?.rules.filter(
        (row) => row.name === incident.name
    );
    const rule = matches?.length === 1 ? matches[0] : undefined;
    const expired = useExpired(
        Math.min(
            Date.parse(rules.data?.inventory?.capturedAt ?? ""),
            rules.dataUpdatedAt
        ) + 180_000
    );
    const stale = expired || !rules.data?.configured || rules.data.stale || rules.isError;
    const unresolved = unavailable ? "Unknown" : "Not resolved";
    return (
        <Inspector
            navigation={
                <AskMira
                    subject={{
                        kind: "incident",
                        id: incident.id,
                        name: incident.name,
                        host: incident.host,
                        at: incident.startedAt,
                        status: unavailable ? "unknown" : incident.state,
                    }}
                />
            }
            compactTitle="Incident"
            title={incidentTitle(incident.name)}
            icon={Radio}
            onClose={onClose}
            titleAccessory={
                <IncidentStatus incident={incident} unavailable={unavailable} />
            }
        >
            <div className="space-y-4">
                <DetailSection icon={BellRing} title="Occurrence" framed={false}>
                    <DetailFacts
                        layout="row"
                        items={[
                            { label: "Rule", value: incident.name },
                            {
                                label: "Severity",
                                value: {
                                    error: "Critical",
                                    warning: "Warning",
                                    info: "Info",
                                }[incident.severity],
                            },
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
                {rule && (
                    <DetailSection
                        icon={Activity}
                        title="Current rule"
                        framed={false}
                        actions={<RuleStatus rule={rule} stale={stale} />}
                    >
                        <DetailFacts
                            layout="row"
                            items={[
                                { label: "Group", value: rule.group },
                                {
                                    label: "Evaluates every",
                                    value: formatMetric(rule.intervalSeconds, "seconds"),
                                },
                                {
                                    label: "Alert delay",
                                    value: formatMetric(rule.durationSeconds, "seconds"),
                                },
                                {
                                    label: "Last evaluated",
                                    value: rule.lastEvaluationAt ? (
                                        <Timestamp value={rule.lastEvaluationAt} />
                                    ) : (
                                        "Not reported"
                                    ),
                                },
                            ]}
                        />
                    </DetailSection>
                )}
            </div>
        </Inspector>
    );
}
