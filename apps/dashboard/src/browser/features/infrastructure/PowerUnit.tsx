import type { UpsMetric } from "@homelab/contracts/infrastructure";
import {
    CapacityReading,
    Card,
    DetailFacts,
    formatMetric,
    MetricStat,
} from "@homelab/ui";
import { BatteryCharging, BatteryWarning, Plug } from "lucide-react";
import { useId } from "react";

import { PowerHistory } from "./PowerHistory";
import { ResourceStatus } from "./ResourceStatus";
import { upsLineState } from "./upsLineState";

/** One UPS as its own surface, named by the host that reads it.
 * @returns The line state, current readings and history of the unit.
 */
export function PowerUnit({
    row,
    stale,
}: {
    readonly row: UpsMetric;
    readonly stale: boolean;
}) {
    const heading = useId();
    // A stale inventory still names the UPS and its fixed limits, but not what it reads now.
    const current = (value: number | null) => (stale ? null : value);
    const load = current(row.load);
    const watts =
        load === null || row.nominalPower === null
            ? null
            : (load / 100) * row.nominalPower;
    const battery = !stale && row.onBattery === true;
    let Icon = Plug;
    if (battery) Icon = row.lowBattery ? BatteryWarning : BatteryCharging;
    return (
        <Card
            aria-labelledby={heading}
            className="space-y-4"
            header={
                <div className="flex items-center gap-3">
                    <div
                        className={`flex size-10 shrink-0 items-center justify-center rounded-lg bg-primary-800 ${battery ? "text-amber-300" : "text-accent-300"}`}
                    >
                        <Icon size={23} aria-hidden="true" />
                    </div>
                    <div className="min-w-0 flex-1">
                        <h3
                            id={heading}
                            className="text-lg font-semibold tracking-tight wrap-anywhere"
                        >
                            UPS
                        </h3>
                        <p className="text-xs text-primary-400">
                            {stale
                                ? `${row.host} · Power source not reported`
                                : `${row.host} · Power source: ${upsLineState(row)}`}
                        </p>
                    </div>
                    <ResourceStatus state={stale ? "unknown" : row.state} />
                </div>
            }
        >
            <div className="@container/readings">
                <div className="grid min-w-0 gap-x-5 gap-y-3 @min-[58rem]/readings:grid-cols-[minmax(0,2fr)_minmax(0,3fr)]">
                    <dl
                        aria-label={`UPS on ${row.host} battery and load`}
                        className="grid min-w-0 grid-cols-2 gap-x-3 gap-y-1 @min-[24rem]/readings:gap-x-5"
                    >
                        <CapacityReading
                            label="Battery charge"
                            value={formatMetric(current(row.charge), "percent")}
                            capacity={
                                row.chargeLow === null
                                    ? undefined
                                    : `Low at ${formatMetric(row.chargeLow, "percent")}`
                            }
                            percent={current(row.charge)}
                            tone="storage"
                        />
                        <CapacityReading
                            label="Load"
                            value={formatMetric(load, "percent")}
                            capacity={
                                row.nominalPower === null
                                    ? undefined
                                    : `${formatMetric(watts, "watts")} of ${formatMetric(row.nominalPower, "watts")}`
                            }
                            percent={load}
                            tone="cpu"
                        />
                    </dl>
                    <dl
                        aria-label={`UPS on ${row.host} runtime and voltage`}
                        className="grid min-w-0 grid-cols-3 content-start gap-x-3 border-t border-primary-700 pt-3 @min-[58rem]/readings:border-t-0 @min-[58rem]/readings:border-l @min-[58rem]/readings:pt-0 @min-[58rem]/readings:pl-5"
                    >
                        <MetricStat
                            appearance="reading"
                            className="row-span-3 grid grid-rows-subgrid"
                            label="Runtime"
                            value={formatMetric(current(row.runtime), "seconds")}
                            {...(row.runtimeLow === null
                                ? {}
                                : {
                                      detail: `Low at ${formatMetric(row.runtimeLow, "seconds")}`,
                                  })}
                        />
                        <MetricStat
                            appearance="reading"
                            className="row-span-3 grid grid-rows-subgrid"
                            label="Input voltage"
                            value={formatMetric(current(row.inputVoltage), "volts")}
                            {...(row.transferLow === null || row.transferHigh === null
                                ? {}
                                : {
                                      detail: `Mains range ${row.transferLow}–${formatMetric(row.transferHigh, "volts")}`,
                                  })}
                        />
                        <MetricStat
                            appearance="reading"
                            className="row-span-3 grid grid-rows-subgrid"
                            label="Battery voltage"
                            value={formatMetric(current(row.batteryVoltage), "volts")}
                        />
                    </dl>
                </div>
            </div>
            {(row.transferLow === null) !== (row.transferHigh === null) && (
                <DetailFacts
                    inline
                    items={[
                        {
                            label: "Transfers to battery below",
                            value: formatMetric(row.transferLow, "volts"),
                        },
                        {
                            label: "Transfers to battery above",
                            value: formatMetric(row.transferHigh, "volts"),
                        },
                    ]}
                />
            )}
            <PowerHistory unit={row} />
        </Card>
    );
}
