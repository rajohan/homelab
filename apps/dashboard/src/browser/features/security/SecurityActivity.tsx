import type { SecurityStatus } from "@homelab/contracts/security";
import { formatChartInterval, IntervalTrack, Timestamp } from "@homelab/ui";
import { ChartNoAxesColumn } from "lucide-react";
import { useState } from "react";

/** Keep a bar visible for a small count beside a much larger one.
 * @param count - Requests in one hour.
 * @param max - The largest hour of the same kind.
 * @returns A CSS height, or none for an hour without requests.
 */
function height(count: number, max: number) {
    return count ? Math.max(10, (count * 100) / max) + "%" : 0;
}

/** Show served and refused requests by hour, with missing coverage named instead of drawn as zero.
 * @param props - What Edge read from the access log of the public apps.
 * @returns Hourly bars with totals, or a statement that no traffic has been read.
 */
export function SecurityActivity({
    traffic,
}: {
    readonly traffic: SecurityStatus["traffic"];
}) {
    const [hovered, setHovered] = useState<number | null>(null);
    const [selected, setSelected] = useState<number | null>(null);
    const hours = traffic.hours.slice(-24);
    if (hours.length === 0)
        return (
            <div className="incident-activity text-xs text-primary-400">
                Edge has not read any traffic yet, so no hourly counts exist.
            </div>
        );
    const current = hours[hovered ?? selected ?? -1];
    const sum = (key: "requests" | "rejected" | "detections") =>
        hours.reduce((total, hour) => total + hour[key], 0);
    const served = Math.max(1, ...hours.map((hour) => hour.requests));
    const refused = Math.max(1, ...hours.map((hour) => hour.rejected));
    const interval = (hour: (typeof hours)[number]) => {
        const start = Date.parse(hour.hour);
        return formatChartInterval({ start, end: start + 3_600_000 }, "full");
    };
    return (
        <div className="incident-activity">
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-primary-300 tabular-nums">
                <span className="me-auto inline-flex items-center gap-1.5 font-medium text-primary-100">
                    <ChartNoAxesColumn size={15} aria-hidden="true" />
                    {current ? interval(current) : "Last " + hours.length + "h"}
                </span>
                <span>
                    Requests <strong>{current?.requests ?? sum("requests")}</strong>
                </span>
                <span>
                    Refused <strong>{current?.rejected ?? sum("rejected")}</strong>
                </span>
                <span>
                    Detections <strong>{current?.detections ?? sum("detections")}</strong>
                </span>
            </div>
            <IntervalTrack
                className="incident-plot"
                label="Requests on the public apps by hour"
                items={hours}
                selected={selected}
                hovered={hovered}
                onPreview={setHovered}
                onSelect={setSelected}
                describe={(hour) =>
                    interval(hour) +
                    ", " +
                    hour.requests +
                    " requests, " +
                    hour.rejected +
                    " refused, " +
                    hour.detections +
                    " detections"
                }
            >
                {(hour) => (
                    <span aria-hidden="true" className="incident-hour security-hour">
                        <span style={{ height: height(hour.requests, served) }} />
                        <span style={{ height: height(hour.rejected, refused) }} />
                    </span>
                )}
            </IntervalTrack>
            {traffic.gapAt && (
                <p className="text-xs text-primary-400">
                    Log lines were skipped <Timestamp value={traffic.gapAt} />. Counts for
                    that hour are a lower bound.
                </p>
            )}
        </div>
    );
}
