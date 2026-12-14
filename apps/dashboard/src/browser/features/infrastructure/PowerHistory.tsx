import {
    type HistoryRange,
    historyRanges,
    type UpsMetric,
} from "@homelab/contracts/infrastructure";
import {
    ErrorNotice,
    LoadingState,
    type MetricUnit,
    TimeRangeSelect,
    TimeSeriesChart,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { powerHistoryOptions } from "./powerHistoryOptions";
import { useMetricsConfigured } from "./useInfrastructure";

const charts: readonly {
    key: "load" | "charge" | "runtime" | "voltage";
    label: string;
    unit: MetricUnit;
}[] = [
    { key: "load", label: "Load", unit: "percent" },
    { key: "charge", label: "Battery charge", unit: "percent" },
    { key: "runtime", label: "Battery runtime", unit: "seconds" },
    { key: "voltage", label: "Input voltage", unit: "volts" },
];

/**
 * Fetch one UPS's historical series, using bounded server-owned queries.
 * @returns Four responsive charts with an explicit time range.
 */
export function PowerHistory({ unit }: { readonly unit: UpsMetric }) {
    const [range, setRange] = useState<HistoryRange>("6h");
    const configured = useMetricsConfigured();
    const query = useQuery({
        ...powerHistoryOptions(unit.id, range),
        enabled: configured,
    });
    if (!configured)
        return (
            <p className="text-sm text-primary-400">Metrics history is not configured.</p>
        );
    return (
        <div className="@container/history space-y-3 border-t border-primary-700 pt-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <h4 className="text-sm font-semibold text-primary-300">History</h4>
                <TimeRangeSelect
                    ranges={historyRanges}
                    value={range}
                    onChange={setRange}
                />
            </div>
            {query.isPending && <LoadingState label="Loading power history…" />}
            {query.isError && <ErrorNotice error={query.error} />}
            {query.data && (
                <div className="grid gap-x-6 gap-y-4 @min-[38rem]/history:grid-cols-2">
                    {charts.map((chart) => (
                        <section
                            key={chart.key}
                            className="min-w-0 border-b border-primary-700/70 pb-3"
                        >
                            <h5 className="mb-2 text-sm font-semibold">{chart.label}</h5>
                            <TimeSeriesChart
                                label={`UPS on ${unit.host}: ${chart.label}`}
                                compact
                                // The battery's 13 V on the mains scale would flatten both lines.
                                series={query.data[chart.key].filter(
                                    (series) => series.key !== "battery"
                                )}
                                unit={chart.unit}
                            />
                        </section>
                    ))}
                </div>
            )}
        </div>
    );
}
