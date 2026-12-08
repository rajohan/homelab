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

const charts: readonly {
    key: "load" | "charge" | "runtime" | "voltage";
    label: string;
    unit: MetricUnit;
}[] = [
    { key: "load", label: "Load", unit: "percent" },
    { key: "charge", label: "Battery charge", unit: "percent" },
    { key: "runtime", label: "Battery runtime", unit: "seconds" },
    { key: "voltage", label: "Voltage", unit: "volts" },
];

/**
 * Fetch one UPS's historical series, using bounded server-owned queries.
 * @returns Four responsive charts with an explicit time range.
 */
export function PowerHistory({ unit }: { readonly unit: UpsMetric }) {
    const [range, setRange] = useState<HistoryRange>("6h");
    const query = useQuery(powerHistoryOptions(unit.id, range));
    return (
        <div className="@container/history mt-3 space-y-3">
            <TimeRangeSelect ranges={historyRanges} value={range} onChange={setRange} />
            {query.isPending && <LoadingState label="Loading power history…" />}
            {query.isError && <ErrorNotice error={query.error} />}
            {query.data && (
                <div className="grid gap-x-6 gap-y-4 @min-[38rem]/history:grid-cols-2">
                    {charts.map((chart) => (
                        <section
                            key={chart.key}
                            className="min-w-0 border-b border-primary-700/70 pb-3"
                        >
                            <h3 className="mb-2 text-sm font-semibold">{chart.label}</h3>
                            <TimeSeriesChart
                                label={`UPS on ${unit.host}: ${chart.label}`}
                                compact
                                series={query.data[chart.key]}
                                unit={chart.unit}
                            />
                        </section>
                    ))}
                </div>
            )}
        </div>
    );
}
