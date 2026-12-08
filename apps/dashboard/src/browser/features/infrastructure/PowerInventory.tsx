import type { UpsMetric } from "@homelab/contracts/infrastructure";
import { DetailEntry, DetailFacts, DetailList, formatMetric } from "@homelab/ui";
import { BatteryCharging } from "lucide-react";

import { PowerHistory } from "./PowerHistory";
import { ResourceStatus } from "./ResourceStatus";
import { upsLineState } from "./upsLineState";

/**
 * Show each UPS with its line state, battery and load, and the limits it reports itself.
 * @returns The monitored UPS units with current readings and history.
 */
export function PowerInventory({ units }: { readonly units: readonly UpsMetric[] }) {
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
                const watts =
                    row.load === null || row.nominalPower === null
                        ? null
                        : (row.load / 100) * row.nominalPower;
                return (
                    <DetailEntry
                        name="UPS"
                        description={row.host}
                        accessory={<ResourceStatus state={row.state} />}
                    >
                        <DetailFacts
                            inline
                            items={[
                                { label: "Power source", value: upsLineState(row) },
                                {
                                    label: "Battery charge",
                                    value: formatMetric(row.charge, "percent"),
                                },
                                {
                                    label: "Battery runtime",
                                    value: formatMetric(row.runtime, "seconds"),
                                },
                                {
                                    label: "Load",
                                    value: formatMetric(row.load, "percent"),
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
                                    value: formatMetric(row.inputVoltage, "volts"),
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
                                    value: formatMetric(row.batteryVoltage, "volts"),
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
