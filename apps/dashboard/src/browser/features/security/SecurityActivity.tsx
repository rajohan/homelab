import type { SecurityStatus } from "@homelab/contracts/security";
import { formatChartInterval, IntervalTrack, Timestamp, useClock } from "@homelab/ui";
import { ChartNoAxesColumn } from "lucide-react";
import { useState } from "react";

const HOUR = 3_600_000;
const SPAN = 24;

type Read = SecurityStatus["traffic"]["hours"][number];
/** One hour of the chart. Edge keeps a record of every hour it read the log through. */
interface Slot {
    readonly start: number;
    readonly read: Read | undefined;
}

/** Keep a bar visible for a small count beside a much larger one.
 * @param count - Requests in one hour.
 * @param max - The largest hour of the same kind.
 * @returns A CSS height, or none for an hour without requests.
 */
function height(count: number, max: number) {
    return count ? Math.max(10, (count * 100) / max) + "%" : 0;
}

/** Name one hour of the chart.
 * @param slot - The hour.
 * @returns Its start and end in the operator's time zone.
 */
function interval(slot: Slot) {
    return formatChartInterval({ start: slot.start, end: slot.start + HOUR }, "full");
}

/** Say what one hour held, for assistive technology.
 * @param slot - The hour.
 * @returns Its counts, or that Edge did not read it.
 */
function describe(slot: Slot) {
    if (!slot.read) return interval(slot) + ", not read by Edge";
    return (
        interval(slot) +
        ", " +
        slot.read.requests +
        (slot.read.requests === 1 ? " request, " : " requests, ") +
        slot.read.rejected +
        " refused by local blocks, " +
        slot.read.listed +
        " refused by lists, " +
        slot.read.matched +
        " served to listed clients, " +
        slot.read.detections +
        (slot.read.detections === 1 ? " alert" : " alerts")
    );
}

/** Show total and refused requests for each of the last 24 hours, with an hour Edge did
 * not read drawn as unread instead of as zero.
 * @param props - What Edge read from the access log of the public apps.
 * @returns Hourly bars with totals, or a statement that no hour was read.
 */
export function SecurityActivity({
    traffic,
}: {
    readonly traffic: SecurityStatus["traffic"];
}) {
    const [hovered, setHovered] = useState<number | null>(null);
    const [selected, setSelected] = useState<number | null>(null);
    const newest = Math.floor(useClock("minute").getTime() / HOUR) * HOUR;
    const records = new Map(traffic.hours.map((hour) => [Date.parse(hour.hour), hour]));
    const slots: Slot[] = Array.from({ length: SPAN }, (_, index) => {
        const start = newest - (SPAN - 1 - index) * HOUR;
        return { start, read: records.get(start) };
    });
    const read = slots.flatMap((slot) => (slot.read ? [slot.read] : []));
    if (read.length === 0)
        return (
            <div className="incident-activity text-xs text-primary-400">
                No traffic data in the last 24 hours.
            </div>
        );
    const selectedIndex = slots.findIndex((slot) => slot.start === selected);
    const current = slots[hovered ?? selectedIndex];
    const missing = current && !current.read;
    const listActivity = read.some((hour) => hour.listed > 0 || hour.matched > 0);
    const sum = (key: "requests" | "rejected" | "listed" | "matched" | "detections") =>
        current
            ? (current.read?.[key] ?? 0)
            : read.reduce((total, hour) => total + hour[key], 0);
    const value = (count: number) => (missing ? "—" : count.toLocaleString("en"));
    const peak = Math.max(1, ...read.map((hour) => hour.requests));
    const refused = Math.max(1, ...read.map((hour) => hour.rejected + hour.listed));
    return (
        <div className="incident-activity security-activity">
            <div className="security-chart-heading">
                <span className="inline-flex items-center gap-1.5 font-medium text-primary-100">
                    <ChartNoAxesColumn size={15} aria-hidden="true" />
                    {current ? <Timestamp value={current.start} /> : "Last 24 hours"}
                </span>
                {read.length < SPAN && (
                    <span className="shrink-0">
                        {missing ? "No data" : read.length + "/" + SPAN + " h"}
                    </span>
                )}
            </div>
            <IntervalTrack
                className="incident-plot"
                label="Requests on the public apps by hour"
                items={slots}
                selected={selectedIndex === -1 ? null : selectedIndex}
                hovered={hovered}
                onPreview={setHovered}
                onSelect={(index) =>
                    setSelected(index === null ? null : (slots[index]?.start ?? null))
                }
                describe={describe}
            >
                {(slot) =>
                    slot.read ? (
                        <span aria-hidden="true" className="incident-hour security-hour">
                            <span style={{ height: height(slot.read.requests, peak) }} />
                            <span
                                style={{
                                    height: height(
                                        slot.read.rejected + slot.read.listed,
                                        refused
                                    ),
                                }}
                            />
                        </span>
                    ) : (
                        <span
                            aria-hidden="true"
                            className="incident-hour security-unread"
                        />
                    )
                }
            </IntervalTrack>
            <div className="security-legend">
                <span>
                    <i className="bg-accent-400" />
                    Requests <strong>{value(sum("requests"))}</strong>
                </span>
                <span>
                    <i className="bg-rose-400" />
                    Refused <strong>{value(sum("rejected") + sum("listed"))}</strong>
                </span>
                <span>
                    Alerts <strong>{value(sum("detections"))}</strong>
                </span>
            </div>
            {listActivity && (
                <p className="text-xs text-primary-400 tabular-nums">
                    List hits · {value(sum("matched"))} served · {value(sum("listed"))}{" "}
                    refused
                </p>
            )}
            {traffic.gapAt && Date.parse(traffic.gapAt) >= newest - (SPAN - 1) * HOUR && (
                <p className="text-xs text-amber-300">
                    Incomplete logs · <Timestamp value={traffic.gapAt} />
                </p>
            )}
        </div>
    );
}
