import { Badge, Button, Notice, Timestamp } from "@homelab/ui";
import { RotateCw } from "lucide-react";
import type { ReactNode } from "react";

import { RestartImpact } from "./RestartImpact";
import {
    incompleteRestart,
    reportedRestart,
    restartLabel,
    type RestartPlan,
    restartTargetName,
} from "./restartNavigation";

function statusLabel(plan: RestartPlan): string {
    if (plan.required === true)
        return plan.kind === "host" ? "Reboot required" : "Restart required";
    if (plan.kind === "service" && plan.active === "inactive") return "Service stopped";
    if (plan.kind === "service" && plan.required === false && incompleteRestart(plan))
        return "Check needed";
    const clear = plan.unit?.startsWith("ha:") ? "No restart requested" : "Up to date";
    if (plan.required === false)
        return plan.kind === "host" ? "No reboot required" : clear;
    if (plan.lastReportedRequired === true)
        return plan.kind === "host"
            ? "Reboot required at last check"
            : "Restart required at last check";
    if (plan.lastReportedRequired === false)
        return plan.kind === "host"
            ? "No reboot required at last check"
            : `${clear} at last check`;
    return plan.kind === "host" ? "Reboot status unknown" : "Restart status unknown";
}

function incompleteNote(plan: RestartPlan) {
    if (!incompleteRestart(plan)) return null;
    const host = plan.kind === "host";
    if (plan.unit === "ha:core" && plan.observed && plan.required === null)
        return "Supervisor has no restart request. The Core restart measurement is unavailable or out of date.";
    const evidence = host ? plan.fleetEvidence : plan.serviceEvidence;
    if (evidence === "not-installed")
        return `Install needrestart on ${plan.host.label} to report pending services.`;
    if (evidence === "check-failed")
        return "The service restart check failed. Refresh to try again.";
    if (host && evidence === "measured")
        return "The service check completed. The host did not report whether a reboot is required.";
    if (plan.observed && host)
        return "The current host reading does not include a service restart report.";
    if (plan.observed && !evidence && plan.inspectTarget !== plan.target)
        return "Waiting for a current host report to determine whether this service needs a restart.";
    if (!plan.observed && plan.capturedAt && !plan.lastReportedAt)
        return (
            <>
                Waiting for a fresh restart check. Last observation{" "}
                <Timestamp value={plan.capturedAt} />.
            </>
        );
    return host
        ? "Waiting for a current host restart check."
        : "Waiting for a current service restart check.";
}

/** Show a single service or host reboot with its current reading, impact and permitted actions.
 * @param props - Current plan, request availability and callbacks for refresh or confirmation.
 * @returns A responsive directory row for one target.
 */
export function RestartTargetCard({
    plan,
    refresh,
    stale,
    onRestart,
}: {
    readonly plan: RestartPlan;
    readonly refresh: ReactNode;
    readonly stale: boolean;
    readonly onRestart: (plan: RestartPlan) => void;
}) {
    const host = plan.kind === "host";
    const name = restartTargetName(plan);
    const previous =
        plan.required === null && typeof plan.lastReportedRequired === "boolean";
    const tone = reportedRestart(plan) || incompleteRestart(plan) ? "warning" : "neutral";
    const hint = incompleteNote(plan);
    const reason =
        hint && !plan.external && plan.inspectTarget === plan.target ? null : plan.reason;
    const label = restartLabel(plan);
    return (
        <li className="@container/target grid min-w-0 grid-cols-[minmax(0,1fr)] items-center gap-x-4 gap-y-2 py-3 text-sm wrap-anywhere first:pt-2 last:pb-0 @min-[39rem]/restarts:grid-cols-[minmax(0,1fr)_auto]">
            <div className="flex min-w-0 items-start gap-2">
                <div className="flex min-w-0 flex-1 flex-wrap items-center gap-x-2 gap-y-1.5">
                    <h4 className="font-medium text-primary-100">
                        {host ? "Host reboot" : label}
                    </h4>
                    <div className="flex flex-wrap items-center gap-1.5">
                        <Badge tone={tone}>{statusLabel(plan)}</Badge>
                        {plan.external && <Badge tone={tone}>Outside dashboard</Badge>}
                        {!plan.external && plan.proxmox && (
                            <Badge tone="info">Via Proxmox</Badge>
                        )}
                    </div>
                    {plan.unit && plan.unit !== plan.label && plan.unit !== label && (
                        <p className="w-full font-mono text-xs text-primary-400">
                            {plan.unit}
                        </p>
                    )}
                </div>
                {refresh}
            </div>
            <RestartImpact plan={plan} stale={stale}>
                {!plan.external && (
                    <Button
                        icon={RotateCw}
                        size="field"
                        className="min-w-26 @max-[17rem]/target:min-w-0 @max-[17rem]/target:px-3 @max-[14rem]/target:[&>svg]:hidden"
                        variant="secondary"
                        disabled={!plan.allowed || stale || previous}
                        aria-label={`${host ? "Reboot" : "Restart"} ${name}`}
                        onClick={() => onRestart(plan)}
                    >
                        {host ? "Reboot" : "Restart"}
                    </Button>
                )}
            </RestartImpact>
            <div className="col-span-full min-w-0 space-y-2 empty:hidden">
                {hint && (
                    <Notice tone="warning">
                        {hint}
                        {previous && plan.lastReportedAt && (
                            <>
                                {" "}
                                Last measured <Timestamp value={plan.lastReportedAt} />.
                            </>
                        )}
                    </Notice>
                )}
                {reason && <p className="text-primary-400">{reason}</p>}
            </div>
        </li>
    );
}
