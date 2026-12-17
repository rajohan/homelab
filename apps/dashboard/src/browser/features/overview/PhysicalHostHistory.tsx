import type {
    HistoryRange,
    InfrastructureHistory,
    InfrastructureHost,
} from "@homelab/contracts/infrastructure";
import {
    ErrorNotice,
    formatMetric,
    LoadingState,
    SectionIcon,
    TimeSeriesChart,
} from "@homelab/ui";
import type { UseQueryResult } from "@tanstack/react-query";
import { ChartLine } from "lucide-react";

import { resourceLabel } from "../operations/resourceLabel";
import type { compareCpu } from "./compareCpu";

/** Show the same window and axis for every host, keeping missing samples as gaps.
 * @param props - A single machine and its independent history result.
 * @returns A chart with the highest observed CPU reading, or the error for this host.
 */
export function PhysicalHostHistory({
    host,
    query,
    range,
    plot: { series, scale },
}: {
    readonly host: InfrastructureHost;
    readonly query: UseQueryResult<InfrastructureHistory>;
    readonly range: HistoryRange;
    readonly plot: ReturnType<typeof compareCpu>[number];
}) {
    let peak = -Infinity;
    for (const { points } of series) {
        for (const point of points) {
            if (point.value !== null && Number.isFinite(point.value))
                peak = Math.max(peak, point.value);
        }
    }
    const name = resourceLabel(host.name);
    return (
        <section
            aria-label={`${name} CPU history`}
            className="flex min-w-0 flex-col gap-2"
        >
            <div className="flex flex-wrap items-center justify-between gap-x-2 gap-y-1">
                <h3 className="flex min-w-0 items-center gap-2 text-sm font-semibold">
                    <SectionIcon icon={ChartLine} />
                    CPU history
                </h3>
                {Number.isFinite(peak) && (
                    <span className="text-xs text-primary-400">
                        Peak{" "}
                        <strong className="font-medium text-primary-200 tabular-nums">
                            {formatMetric(peak, "percent")}
                        </strong>
                    </span>
                )}
            </div>
            {query.isPending && <LoadingState label={`Loading ${name} CPU history…`} />}
            {query.isError && <ErrorNotice error={query.error} />}
            {query.data && (
                <TimeSeriesChart
                    fill
                    compact
                    label={`${name} CPU over the last ${range}`}
                    series={series}
                    scale={scale}
                    unit="percent"
                />
            )}
        </section>
    );
}
