import type { CalendarInput } from "@homelab/contracts/miraCalendar";
import { Fieldset, FormField, Notice, Select } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { BellRing, Box, Server } from "lucide-react";

import { monitoringRules } from "../alerts/incidentQueries";
import { incidentTitle } from "../alerts/incidentTitle";
import { useInfrastructure } from "../infrastructure/useInfrastructure";
import { resourceLabel } from "../operations/resourceLabel";

export type MaintenanceScope = NonNullable<CalendarInput["maintenance"]>;

function choices(
    items: string[],
    saved: string | undefined,
    label: (name: string) => string
) {
    return [...new Set([...items, ...(saved ? [saved] : [])])]
        .filter(
            (item) =>
                item.trim() === item &&
                item.length > 0 &&
                item.length <= 160 &&
                !/[*?]/.test(item)
        )
        .toSorted((a, b) => a.localeCompare(b))
        .map((value) => ({ value, label: label(value) }));
}

/** Select a precise target and optionally delay a single incident automation.
 * @param props - A timed calendar draft and the scope selected by the operator.
 * @returns The current inventory with an existing choice preserved during refresh. */
export function MaintenanceFields({
    value,
    onChange,
}: {
    readonly value: MaintenanceScope;
    readonly onChange: (next: MaintenanceScope) => void;
}) {
    const { inventory, stale, query } = useInfrastructure();
    const rules = useQuery(monitoringRules);
    const applications = [
        ...(inventory?.applications ?? []),
        ...(inventory?.services ?? []),
    ];
    const hosts = choices(
        [
            ...(inventory?.hosts ?? []).map((h) => h.host || h.name),
            ...applications.map((app) => app.host),
        ],
        value.host,
        resourceLabel
    );
    const services = choices(
        applications.filter((app) => app.host === value.host).map((app) => app.name),
        value.service ?? undefined,
        resourceLabel
    );
    const alerts = choices(
        (rules.data?.inventory?.rules ?? []).map((rule) => rule.name),
        value.deferRule ?? undefined,
        incidentTitle
    );
    return (
        <Fieldset legend="Expected interruption">
            <div className="grid gap-3 @min-[34rem]/inspector:grid-cols-2">
                <FormField label="Host">
                    <Select
                        icon={Server}
                        className="w-full"
                        value={value.host}
                        options={[
                            {
                                value: "",
                                label: query.isPending ? "Reading hosts…" : "Choose host",
                                disabled: true,
                            },
                            ...hosts,
                        ]}
                        onChange={(host) => onChange({ host })}
                    />
                </FormField>
                <FormField label="Service">
                    <Select
                        icon={Box}
                        className="w-full"
                        disabled={!value.host || services.length === 0}
                        value={value.service ?? ""}
                        options={[{ value: "", label: "All services" }, ...services]}
                        onChange={(service) =>
                            onChange({
                                host: value.host,
                                ...(service ? { service } : {}),
                            })
                        }
                    />
                </FormField>
            </div>
            {stale && !query.isPending && (
                <Notice tone="warning">
                    {inventory
                        ? "Host inventory may be out of date."
                        : "Host inventory is unavailable."}
                </Notice>
            )}
            <FormField
                label="Defer investigation"
                description={
                    value.deferRule
                        ? "Only new warnings and informational incidents for this rule wait until the window ends. Alerts and critical investigations stay on."
                        : "All investigations and alerts stay on."
                }
            >
                <Select
                    icon={BellRing}
                    className="w-full"
                    disabled={!value.host || alerts.length === 0}
                    value={value.deferRule ?? ""}
                    options={[{ value: "", label: "No deferral" }, ...alerts]}
                    onChange={(deferRule) =>
                        onChange({
                            host: value.host,
                            ...(value.service ? { service: value.service } : {}),
                            ...(deferRule ? { deferRule } : {}),
                        })
                    }
                />
            </FormField>
            {!rules.isPending &&
                (!rules.data?.configured || rules.data.stale || rules.isError) && (
                    <Notice tone="warning">
                        Current monitoring rules are unavailable.
                    </Notice>
                )}
        </Fieldset>
    );
}
