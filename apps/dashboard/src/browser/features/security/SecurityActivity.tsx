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
        " requests, " +
        slot.read.rejected +
        " refused by local blocks, " +
        slot.read.listed +
        " refused by lists, " +
        slot.read.matched +
        " served to listed clients, " +
        slot.read.detections +
        " detections"
    );
}

/** Show served and refused requests for each of the last 24 hours, with an hour Edge did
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
                Edge has not read the access log in the last 24 hours, so no hourly counts
                exist.
            </div>
        );
    const current = slots[hovered ?? selected ?? -1];
    const sum = (key: "requests" | "rejected" | "listed" | "matched" | "detections") =>
        current?.read
            ? current.read[key]
            : read.reduce((total, hour) => total + hour[key], 0);
    const served = Math.max(1, ...read.map((hour) => hour.requests));
    const refused = Math.max(1, ...read.map((hour) => hour.rejected + hour.listed));
    return (
        <div className="incident-activity">
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-primary-300 tabular-nums">
                <span className="me-auto inline-flex items-center gap-1.5 font-medium text-primary-100">
                    <ChartNoAxesColumn size={15} aria-hidden="true" />
                    {current ? interval(current) : "Last 24h"}
                </span>
                {current && !current.read ? (
                    <span>Not read by Edge</span>
                ) : (
                    <>
                        <span>
                            Requests <strong>{sum("requests")}</strong>
                        </span>
                        <span>
                            Refused <strong>{sum("rejected") + sum("listed")}</strong>
                            {sum("listed") > 0 && " · " + sum("listed") + " by lists"}
                        </span>
                        {sum("matched") > 0 && (
                            <span>
                                Listed, served <strong>{sum("matched")}</strong>
                            </span>
                        )}
                        <span>
                            Detections <strong>{sum("detections")}</strong>
                        </span>
                    </>
                )}
            </div>
            <IntervalTrack
                className="incident-plot"
                label="Requests on the public apps by hour"
                items={slots}
                selected={selected}
                hovered={hovered}
                onPreview={setHovered}
                onSelect={setSelected}
                describe={describe}
            >
                {(slot) =>
                    slot.read ? (
                        <span aria-hidden="true" className="incident-hour security-hour">
                            <span
                                style={{ height: height(slot.read.requests, served) }}
                            />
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
            {read.length < SPAN && (
                <p className="text-xs text-primary-400">
                    Edge read {read.length} of the last {SPAN} hours. The hatched hours
                    were not read, and the totals leave them out.
                </p>
            )}
            {traffic.gapAt && (
                <p className="text-xs text-primary-400">
                    Log lines were skipped <Timestamp value={traffic.gapAt} />. Counts for
                    that hour are a lower bound.
                </p>
            )}
        </div>
    );
}
