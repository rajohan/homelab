import { calendarFields } from "@homelab/contracts/generated/tools";
import { Fieldset, MultiSelect, Notice } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { BellRing, Server } from "lucide-react";

import { monitoringRules } from "../alerts/incidentQueries";
import { incidentTitle } from "../alerts/incidentTitle";
import { useInfrastructure } from "../infrastructure/useInfrastructure";
import { resourceLabel } from "../operations/resourceLabel";
import type { MaintenanceDraft } from "./maintenanceScope";
import { MaintenanceTarget } from "./MaintenanceTarget";

function choices(items: string[], saved: string[], label: (name: string) => string) {
    const current = new Set(
        items.filter(
            (value) =>
                value.trim() === value &&
                value.length > 0 &&
                value.length <=
                    calendarFields.maintenance.properties.targets.items.properties.host
                        .maxLength &&
                !/[*?\p{Cc}]/u.test(value)
        )
    );
    const names = [...new Set([...current, ...saved])].toSorted((a, b) =>
        a.localeCompare(b)
    );
    const groups = Map.groupBy(names, label);
    return names.map((value) => {
        const title = label(value);
        // A readable title can stand for more than one case-sensitive identifier.
        const distinct = (groups.get(title)?.length ?? 0) > 1;
        return {
            value,
            label: distinct ? value : title,
            alias: distinct ? title : value,
            ...(current.has(value)
                ? {}
                : { detail: "Saved selection · Not currently listed" }),
        };
    });
}

/** Choose host-specific services and the alert rules whose investigations can wait.
 * @param props - Selection in the current calendar draft and its update handler.
 * @returns Host, service and rule pickers that preserve exact names across refreshes.
 */
export function MaintenanceFields({
    value: { targets, deferRules },
    onChange,
}: {
    readonly value: MaintenanceDraft;
    readonly onChange: (next: MaintenanceDraft) => void;
}) {
    const { inventory, stale, query } = useInfrastructure();
    const rules = useQuery(monitoringRules);
    // Probes may identify a grouping such as "dns" as their display host.
    // A check name is not an incident's service label.
    const services = [
        ...(inventory?.applications ?? []),
        ...(inventory?.services ?? []).filter((item) => item.kind !== "probe"),
    ];
    const selected = targets.map(({ host }) => host);
    const hosts = choices(
        [
            ...(inventory?.hosts ?? []).flatMap((item) => (item.host ? [item.host] : [])),
            ...services.map((item) => item.host),
        ],
        selected,
        resourceLabel
    );
    const alerts = choices(
        (rules.data?.inventory?.rules ?? [])
            .filter((rule) => rule.deferralCandidate)
            .map((rule) => rule.name),
        deferRules,
        incidentTitle
    );
    const ready =
        !rules.isPending && rules.data?.configured && !rules.data.stale && !rules.isError;
    const placeholder =
        ready && alerts.length === 0 ? "No eligible rules" : "No deferral";
    const savedMissing =
        hosts.some((host) => host.detail) ||
        alerts.some((rule) => rule.detail) ||
        targets.some(
            ({ host, services: scope }) =>
                scope !== "all" &&
                scope.only.some(
                    (name) =>
                        !services.some((item) => item.host === host && item.name === name)
                )
        );
    return (
        <Fieldset legend="Expected interruption" hideLegend>
            <MultiSelect
                icon={Server}
                label="Hosts"
                placeholder={query.isPending ? "Reading hosts…" : "Choose hosts"}
                options={hosts}
                value={selected}
                disabled={hosts.length === 0}
                bulk
                onChange={(names) =>
                    onChange({
                        targets: names.map(
                            (host) =>
                                targets.find((item) => item.host === host) ?? {
                                    host,
                                    services:
                                        deferRules.length > 0 ? { only: [] } : "all",
                                }
                        ),
                        deferRules: names.length > 0 ? deferRules : [],
                    })
                }
            />
            {stale && !query.isPending && (
                <Notice tone="warning">
                    {inventory
                        ? "Host inventory may be out of date."
                        : "Host inventory is unavailable."}
                </Notice>
            )}
            {targets.length > 0 && (
                <div className="divide-y divide-primary-700 rounded-xl border border-primary-700 bg-surface-panel">
                    {targets.map(({ host, services: selection }) => {
                        const name =
                            hosts.find((item) => item.value === host)?.label ??
                            resourceLabel(host);
                        const setServices = (next: typeof selection) =>
                            onChange({
                                targets: targets.map((item) =>
                                    item.host === host ? { host, services: next } : item
                                ),
                                deferRules,
                            });
                        const chosen = selection === "all" ? [] : selection.only;
                        const options = choices(
                            services
                                .filter((item) => item.host === host)
                                .map((item) => item.name),
                            chosen,
                            resourceLabel
                        );
                        return (
                            <MaintenanceTarget
                                key={host}
                                name={name}
                                options={options}
                                value={selection}
                                onChange={setServices}
                            />
                        );
                    })}
                </div>
            )}
            <MultiSelect
                label="Defer investigation"
                icon={BellRing}
                disabled={targets.length === 0 || alerts.length === 0}
                options={alerts}
                placeholder={rules.isPending ? "Reading rules…" : placeholder}
                value={deferRules}
                onChange={(next) => onChange({ targets, deferRules: next })}
                description={
                    deferRules.length > 0
                        ? "Only new matching warnings and info wait. Critical investigations and alerts stay on."
                        : "All investigations and alerts stay on."
                }
            />
            {ready && !stale && savedMissing && (
                <Notice tone="warning">
                    Some saved choices are no longer listed. Review the selected hosts,
                    services and rules.
                </Notice>
            )}
            {!ready && !rules.isPending && (
                <Notice tone="warning">Current monitoring rules are unavailable.</Notice>
            )}
        </Fieldset>
    );
}
