import {
    type HistoryRange,
    historyRanges,
    type UpsMetric,
} from "@homelab/contracts/infrastructure";
import {
    ChoiceBar,
    ErrorNotice,
    LoadingState,
    TimeRangeSelect,
    TimeSeriesChart,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Battery, ChartNoAxesCombined, Gauge, Timer, Zap } from "lucide-react";
import { useState } from "react";

import { resourceLabel } from "../operations/resourceLabel";
import { powerHistoryOptions } from "./powerHistoryOptions";
import { useMetricsConfigured } from "./useInfrastructure";

const charts = [
    { key: "charge", label: "Battery charge", unit: "percent", icon: Battery },
    { key: "runtime", label: "Estimated runtime", unit: "seconds", icon: Timer },
    { key: "load", label: "Load", unit: "percent", icon: Gauge },
    { key: "voltage", label: "Voltage", unit: "volts", icon: Zap },
] as const;
const voltages = [
    { value: "input", label: "Input" },
    { value: "battery", label: "Battery" },
] as const;

/**
 * Inspect all five historical UPS measurements with one bounded query.
 * @param props - The inventory identity of the unit.
 * @returns Four charts with a common period and independent voltage scales.
 */
export function PowerHistory({ unit }: { readonly unit: UpsMetric }) {
    const [range, setRange] = useState<HistoryRange>("6h");
    const [voltage, setVoltage] = useState<"input" | "battery">("input");
    const configured = useMetricsConfigured();
    const query = useQuery({
        ...powerHistoryOptions(unit.id, range),
        enabled: configured,
    });
    if (!configured)
        return (
            <p className="text-sm text-primary-400">Metrics history is not configured.</p>
        );
    const history = query.data;
    const selected =
        history?.voltage.find((series) => series.key === voltage) ?? history?.voltage[0];
    const choice = voltages.find((item) => item.value === selected?.key);
    return (
        <div className="@container/history space-y-3 border-t border-primary-700 pt-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <h3 className="flex items-center gap-2 text-base font-semibold tracking-tight">
                    <ChartNoAxesCombined
                        size={17}
                        aria-hidden="true"
                        className="text-accent-300"
                    />
                    Power history
                </h3>
                <TimeRangeSelect
                    ranges={historyRanges}
                    value={range}
                    onChange={setRange}
                />
            </div>
            {query.isPending && <LoadingState label="Loading power history…" />}
            {query.isError && <ErrorNotice error={query.error} />}
            {history && (
                <div className="grid gap-3 @min-[40rem]/history:grid-cols-2">
                    {charts.map(({ key, label, unit: metric, icon: Icon }) => {
                        const showChoice =
                            key === "voltage" && history.voltage.length > 1;
                        const title =
                            key === "voltage" && choice
                                ? choice.label + " voltage"
                                : label;
                        // Plotting a 13 V battery against a 230 V mains scale obscures both traces.
                        const series =
                            key === "voltage" && selected ? [selected] : history[key];
                        return (
                            <section
                                key={key}
                                className="ups-chart min-w-0 rounded-xl border border-primary-700 bg-surface-card p-3 @min-[30rem]/history:p-4"
                                data-series={key}
                            >
                                <div className="mb-2 flex min-h-9 flex-wrap items-center justify-between gap-2">
                                    <h4 className="flex items-center gap-2 text-sm font-medium">
                                        <Icon size={16} aria-hidden="true" />
                                        {showChoice ? label : title}
                                    </h4>
                                    {showChoice && (
                                        <ChoiceBar
                                            label="Voltage source"
                                            options={voltages}
                                            value={choice?.value ?? voltage}
                                            onChange={setVoltage}
                                        />
                                    )}
                                </div>
                                <TimeSeriesChart
                                    label={`UPS on ${resourceLabel(unit.host)}: ${title}`}
                                    compact
                                    series={series}
                                    unit={metric}
                                />
                            </section>
                        );
                    })}
                </div>
            )}
        </div>
    );
}
