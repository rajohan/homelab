import type { UpsMetric } from "@homelab/contracts/infrastructure";
import { DetailEntry, DetailFacts, DetailList, formatMetric } from "@homelab/ui";
import { BatteryCharging } from "lucide-react";

import { PowerHistory } from "./PowerHistory";
import { ResourceStatus } from "./ResourceStatus";
import { upsLineState } from "./upsLineState";

/**
 * Show each UPS with its line state, battery and load, and the limits it reports itself.
 * @returns The monitored UPS units with current readings and history; a stale inventory shows neither state nor readings as current.
 */
export function PowerInventory({
    units,
    stale,
}: {
    readonly units: readonly UpsMetric[];
    readonly stale: boolean;
}) {
    // A stale inventory still names the UPS and its fixed limits, but not what it reads now.
    const current = (value: number | null) => (stale ? null : value);
    return (
        <DetailList
            icon={BatteryCharging}
            title="Uninterruptible power"
            rows={units}
            getKey={(row) => row.id}
            showSort={false}
            sorts={[{ label: "Host", value: (row) => row.host }]}
            empty="No UPS reported."
            render={(row) => {
                const load = current(row.load);
                const watts =
                    load === null || row.nominalPower === null
                        ? null
                        : (load / 100) * row.nominalPower;
                return (
                    <DetailEntry
                        name="UPS"
                        description={row.host}
                        accessory={
                            <ResourceStatus state={stale ? "unknown" : row.state} />
                        }
                    >
                        <DetailFacts
                            inline
                            items={[
                                {
                                    label: "Power source",
                                    value: stale ? "Not reported" : upsLineState(row),
                                },
                                {
                                    label: "Battery charge",
                                    value: formatMetric(current(row.charge), "percent"),
                                },
                                {
                                    label: "Battery runtime",
                                    value: formatMetric(current(row.runtime), "seconds"),
                                },
                                {
                                    label: "Load",
                                    value: formatMetric(load, "percent"),
                                },
                                {
                                    label: "Estimated draw",
                                    value: formatMetric(watts, "watts"),
                                },
                                {
                                    label: "Rated power",
                                    value: formatMetric(row.nominalPower, "watts"),
                                },
                                {
                                    label: "Input voltage",
                                    value: formatMetric(
                                        current(row.inputVoltage),
                                        "volts"
                                    ),
                                },
                                {
                                    label: "Transfers to battery below",
                                    value: formatMetric(row.transferLow, "volts"),
                                },
                                {
                                    label: "Transfers to battery above",
                                    value: formatMetric(row.transferHigh, "volts"),
                                },
                                {
                                    label: "Battery voltage",
                                    value: formatMetric(
                                        current(row.batteryVoltage),
                                        "volts"
                                    ),
                                },
                                {
                                    label: "Low battery at",
                                    value: formatMetric(row.chargeLow, "percent"),
                                },
                                {
                                    label: "Low runtime at",
                                    value: formatMetric(row.runtimeLow, "seconds"),
                                },
                            ]}
                        />
                        <PowerHistory unit={row} />
                    </DetailEntry>
                );
            }}
        />
    );
}
