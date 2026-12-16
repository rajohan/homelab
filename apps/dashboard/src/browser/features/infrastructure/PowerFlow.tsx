import type { UpsMetric } from "@homelab/contracts/infrastructure";
import { formatMetric, type MetricUnit } from "@homelab/ui";
import {
    Battery,
    BatteryFull,
    BatteryLow,
    BatteryMedium,
    BatteryWarning,
    Gauge,
    Plug,
    Timer,
    Unplug,
} from "lucide-react";

function batterySymbol(charge: number | null) {
    if (charge === null || charge <= 0) return Battery;
    if (charge < 33) return BatteryLow;
    if (charge < 80) return BatteryMedium;
    return BatteryFull;
}

function withUnit(value: number | null, unit: MetricUnit) {
    return formatMetric(value, unit).replace(" ", "\u00A0");
}

/**
 * Visualize confirmed mains or battery operation and separate equipment limits from live values.
 * @param props - One UPS. Stale readings never indicate an active source or a countdown.
 * @returns A responsive diagram and the device's own low-battery thresholds.
 */
export function PowerFlow({
    row,
    stale,
}: {
    readonly row: UpsMetric;
    readonly stale: boolean;
}) {
    const display = (value: number | null, unit: MetricUnit) =>
        stale || value === null ? "—" : withUnit(value, unit);
    const battery = stale ? null : row.onBattery;
    const critical = !stale && (row.lowBattery || row.forcedShutdown);
    const loadWatts =
        row.load === null || row.nominalPower === null
            ? null
            : (row.load * row.nominalPower) / 100;
    const charge = stale ? null : row.charge;
    const range = [row.transferLow, row.transferHigh].every((value) => value !== null)
        ? `${row.transferLow}–${withUnit(row.transferHigh, "volts")}`
        : null;
    const loadDetail =
        loadWatts === null || stale
            ? `Rated ${withUnit(row.nominalPower, "watts")}`
            : `≈ ${display(loadWatts, "watts")} of ${withUnit(row.nominalPower, "watts")}`;
    const nodes = [
        {
            label: "Input",
            icon: battery ? Unplug : Plug,
            value: display(row.inputVoltage, "volts"),
            detail: range ? "Range " + range : null,
        },
        {
            label: "Battery",
            icon: critical ? BatteryWarning : batterySymbol(charge),
            value: display(charge, "percent"),
            detail: display(row.batteryVoltage, "volts"),
        },
        {
            label: "Load",
            icon: Gauge,
            value: display(row.load, "percent"),
            detail: row.nominalPower === null ? null : loadDetail,
        },
    ];
    const supply = battery ? "battery" : "mains";
    const state = battery === null ? "unknown" : supply;
    return (
        <div className="@container/power">
            <div className="grid items-stretch gap-3 @min-[50rem]/power:grid-cols-[minmax(0,1fr)_minmax(15rem,0.42fr)]">
                <dl
                    aria-label="UPS power readings"
                    className="ups-path"
                    data-source={state}
                    data-critical={critical || undefined}
                >
                    {nodes.map(({ label, icon: Icon, value, detail }) => (
                        <div key={label}>
                            <dt>
                                <span className="power-node" aria-hidden="true">
                                    <Icon />
                                </span>
                                {label}
                            </dt>
                            <dd className="text-lg leading-tight font-semibold tracking-tight text-primary-50 @min-[23rem]/power:text-2xl">
                                {value}
                            </dd>
                            <dd className="text-xs leading-relaxed text-balance text-primary-400">
                                {detail}
                            </dd>
                        </div>
                    ))}
                </dl>
                <div className="flex min-w-0 flex-wrap items-center justify-between gap-x-4 gap-y-3 rounded-xl border border-primary-700 bg-surface-card p-4 @min-[50rem]/power:flex-col @min-[50rem]/power:items-stretch @min-[50rem]/power:justify-center @min-[50rem]/power:p-5">
                    <div className="min-w-0">
                        <h3 className="flex items-center gap-2 text-sm font-medium text-primary-300">
                            <Timer size={16} aria-hidden="true" />
                            Estimated runtime
                        </h3>
                        <p
                            className={`mt-1.5 text-3xl font-semibold tracking-tight wrap-anywhere tabular-nums ${critical ? "text-rose-300" : "text-primary-50"}`}
                        >
                            {display(row.runtime, "seconds")}
                        </p>
                    </div>
                    {(row.runtimeLow !== null || row.chargeLow !== null) && (
                        <dl className="grid min-w-0 gap-1.5 text-xs text-primary-400 tabular-nums">
                            {row.runtimeLow !== null && (
                                <div className="flex flex-wrap justify-between gap-x-3">
                                    <dt>Low runtime</dt>
                                    <dd className="font-medium text-primary-200">
                                        {formatMetric(row.runtimeLow, "seconds")}
                                    </dd>
                                </div>
                            )}
                            {row.chargeLow !== null && (
                                <div className="flex flex-wrap justify-between gap-x-3">
                                    <dt>Low charge</dt>
                                    <dd className="font-medium text-primary-200">
                                        {formatMetric(row.chargeLow, "percent")}
                                    </dd>
                                </div>
                            )}
                        </dl>
                    )}
                </div>
            </div>
            {range === null &&
                (row.transferLow !== null || row.transferHigh !== null) && (
                    <p className="mt-3 text-xs text-primary-400">
                        {row.transferLow === null
                            ? `Transfers to battery above ${withUnit(row.transferHigh, "volts")}`
                            : `Transfers to battery below ${formatMetric(row.transferLow, "volts")}`}
                    </p>
                )}
        </div>
    );
}
