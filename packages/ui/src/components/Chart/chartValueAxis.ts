import type { MetricUnit } from "../../lib/formatMetric";
import type { ChartSeries } from "./chartData";

/**
 * Fit a capacity chart to its measured ceiling instead of rounding up to a nice scale.
 * @param series - The displayed measurements for the selected historical window.
 * @param metric - Keep percentage axes within 100% unless the data itself exceeds it.
 * @param capacityKey - Optional series identifying the measured capacity.
 * @returns Exact bounds and evenly spaced ticks, or automatic scaling without capacity.
 */
export function chartValueAxis(
    series: readonly ChartSeries[],
    metric: MetricUnit,
    capacityKey?: string
) {
    let low = 0,
        high = 0,
        any = false,
        capacity = false;
    for (const entry of series)
        for (const { value } of entry.points) {
            if (value === null || !Number.isFinite(value)) continue;
            any = true;
            if (entry.key === capacityKey && value > 0) capacity = true;
            low = Math.min(low, value);
            high = Math.max(high, value);
        }
    if (!any) return { minimum: 0, maximum: 1, ticks: [] };
    const step = 10 ** Math.floor(Math.log10((high - low || 1) / 4));
    const unit = Math.ceil((high - low || 1) / 4 / step) * step;
    const minimum = capacity ? low : Math.floor(low / unit) * unit;
    const ceiling = capacity
        ? high
        : minimum + Math.max(4, Math.ceil((high - minimum) / unit)) * unit;
    const maximum =
        metric === "percent" && high <= 100 ? Math.min(100, ceiling) : ceiling;
    const ticks = Array.from(
        { length: 5 },
        (_, i) => minimum + ((maximum - minimum) * i) / 4
    );
    return { minimum, maximum, ticks };
}
