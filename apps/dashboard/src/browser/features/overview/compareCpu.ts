import type {
    HistoryRange,
    InfrastructureHistory,
} from "@homelab/contracts/infrastructure";
import { chartValueAxis } from "@homelab/ui";

const hours: Record<HistoryRange, number> = { "1h": 1, "6h": 6, "24h": 24, "7d": 168 };

/** Compare host histories at the latest capture, even if some hosts stopped reporting earlier.
 * @param histories - Independent reads in physical host order, including missing results.
 * @param range - Requested interval, identical for every host.
 * @returns Each host's in-window samples and a common horizontal and vertical scale.
 */
export function compareCpu(
    histories: readonly (InfrastructureHistory | undefined)[],
    range: HistoryRange
) {
    const end = Math.max(
        0,
        ...histories.map((h) => (h ? Date.parse(h.capturedAt) || 0 : 0))
    );
    const start = end - hours[range] * 3_600_000;
    const plots = histories.map((history) =>
        (history?.cpu ?? []).map((line) => ({
            ...line,
            points: line.points.filter(({ time }) => time >= start && time <= end),
        }))
    );
    const scale = { ...chartValueAxis(plots.flat(), "percent"), start, end };
    return plots.map((series) => ({ series, scale }));
}
