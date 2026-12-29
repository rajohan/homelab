import type { SecurityOverview, SecurityStatus } from "@homelab/contracts/security";
import {
    Badge,
    DetailFacts,
    DetailSection,
    Inspector,
    Notice,
    Timestamp,
} from "@homelab/ui";
import { Clock, Shield, SlidersHorizontal } from "lucide-react";

import { AskMira } from "../operator/AskMira";
import { LastChange } from "./LastChange";
import { listNames, modeLabels, modeTones, who } from "./securityRows";

/** Inspect the effective scope and the operator's last request separately.
 * @param props - A single observation, the last action, freshness and close handler.
 * @returns The status inspector, including the policy available for automatic recovery.
 */
export function ProtectionDetails({
    status,
    change,
    unavailable,
    onClose,
}: {
    readonly status: SecurityStatus;
    readonly change: SecurityOverview["change"];
    readonly unavailable: boolean;
    readonly onClose: () => void;
}) {
    const { requested, policy, terms, health, administration } = status;
    const scope = terms ?? policy;
    return (
        <Inspector
            title="Mode details"
            icon={SlidersHorizontal}
            returnTo="security"
            navigation={
                <AskMira
                    subject={{
                        kind: "security check",
                        name: "Blocking mode",
                        host: "edge",
                        service: "CrowdSec",
                        at: status.checkedAt,
                        status: unavailable ? "Unknown" : modeLabels[status.actual],
                    }}
                />
            }
            titleAccessory={
                <Badge tone={unavailable ? "warning" : modeTones[status.actual]}>
                    {unavailable ? "Last known" : modeLabels[status.actual]}
                </Badge>
            }
            onClose={onClose}
        >
            <div className="space-y-4 wrap-anywhere">
                <DetailSection icon={Shield} title="Protection" framed={false}>
                    <DetailFacts
                        layout="list"
                        items={[
                            ...(unavailable
                                ? [
                                      {
                                          label: "Last reported",
                                          value: modeLabels[status.actual],
                                      },
                                  ]
                                : []),
                            {
                                label: "Checked",
                                value: <Timestamp value={status.checkedAt} />,
                            },
                            ...(requested
                                ? [
                                      {
                                          label: "Requested",
                                          value: modeLabels[requested.mode],
                                      },
                                      {
                                          label: "Requested by",
                                          value: who(requested.actor, true),
                                      },
                                      {
                                          label: "Requested at",
                                          value: <Timestamp value={requested.at} />,
                                      },
                                  ]
                                : []),
                            {
                                label: "Automatic resume",
                                value: policy ? "After checks pass" : "Off",
                            },
                            ...(policy
                                ? [
                                      {
                                          label: "Confirmed by",
                                          value: who(policy.actor, true),
                                      },
                                      {
                                          label: "Confirmed at",
                                          value: <Timestamp value={policy.confirmedAt} />,
                                      },
                                  ]
                                : []),
                        ]}
                    />
                </DetailSection>
                {scope && (
                    <DetailSection
                        title={terms ? "Blocking scope" : "Saved scope"}
                        icon={SlidersHorizontal}
                    >
                        <DetailFacts
                            layout="list"
                            items={[
                                { label: "Public apps", value: scope.hosts.join(", ") },
                                {
                                    label: "Rules",
                                    value:
                                        scope.scenarios
                                            .map(
                                                (name) =>
                                                    status.scenarios.find(
                                                        (row) => row.name === name
                                                    )?.label ?? name
                                            )
                                            .join(", ") || "None",
                                },
                                {
                                    label: "Local blocks",
                                    value: scope.banMinutes + " min per address",
                                },
                                {
                                    label: "External lists",
                                    value: listNames(status, scope.lists),
                                    ...(scope.lists.length > 0
                                        ? {
                                              detail: "Until each entry expires or is removed.",
                                          }
                                        : {}),
                                },
                            ]}
                        />
                    </DetailSection>
                )}
                <DetailSection title="Last checks" icon={Clock}>
                    <DetailFacts
                        layout="list"
                        items={[
                            { label: "Agent", value: health.agentAt },
                            { label: "Fail-safe", value: health.guardAt },
                            { label: "CrowdSec", value: health.detectorAt },
                            { label: "Protected addresses", value: health.addressesAt },
                            { label: "Block route", value: terms?.routeConfirmedAt },
                            {
                                label: "Auth and Dashboard routes",
                                value: administration?.checkedAt,
                            },
                        ].map(({ label, value }) => ({
                            label,
                            value: value ? <Timestamp value={value} /> : "Not reported",
                        }))}
                    />
                    {administration?.failure && (
                        <Notice tone="warning">{administration.failure}</Notice>
                    )}
                </DetailSection>
                {change && <LastChange change={change} />}
            </div>
        </Inspector>
    );
}
