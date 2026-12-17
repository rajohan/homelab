import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { formatDateTimeParts } from "@homelab/ui";
import { ArrowDownLeft, ArrowUpRight, ChartNoAxesColumn } from "lucide-react";
import { useState } from "react";

const time = (v: string) => formatDateTimeParts(v)[1].slice(0, 5);

type Hours = NonNullable<ToolContracts["ops_alerts_list"]["unpagedOutput"]["activity"]>;

/** Compare openings and resolutions in 24 rolling hours, independently of the filtered list.
 * @param props - Complete oldest-first buckets from one observation. A missing series stays unknown.
 * @returns Paired bars with a single keyboard stop for hourly inspection.
 */
export function IncidentActivity({ hours }: { readonly hours: Hours }) {
    const [index, setIndex] = useState<number>();
    const [focus, setFocus] = useState(false);
    const last = hours.length - 1;
    const cursor = index ?? last;
    const selected = hours[cursor];
    const current = selected && (index !== undefined || focus) ? selected : undefined;
    const max = Math.max(1, ...hours.flatMap((h) => [h.opened, h.resolved]));
    const total = (key: "opened" | "resolved") =>
        hours.reduce((sum, h) => sum + h[key], 0);
    const windowLabel = selected
        ? time(selected.start) +
          "–" +
          time(new Date(Date.parse(selected.start) + 3_600_000).toISOString())
        : "";
    return (
        <div className="incident-activity">
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-primary-300 tabular-nums">
                <span className="me-auto inline-flex items-center gap-1.5 font-medium text-primary-100">
                    <ChartNoAxesColumn size={15} aria-hidden="true" />
                    {current ? windowLabel : "Last 24h"}
                </span>
                <span className="inline-flex items-center gap-1">
                    <ArrowUpRight
                        size={14}
                        className="text-amber-300"
                        aria-hidden="true"
                    />
                    Opened <strong>{current?.opened ?? total("opened")}</strong>
                </span>
                <span className="inline-flex items-center gap-1">
                    <ArrowDownLeft
                        size={14}
                        className="text-emerald-300"
                        aria-hidden="true"
                    />
                    Resolved <strong>{current?.resolved ?? total("resolved")}</strong>
                </span>
            </div>
            <div className="incident-plot">
                {hours.map((hour, i) => (
                    <span
                        key={i}
                        aria-hidden="true"
                        className="incident-hour"
                        data-current={hour === current || undefined}
                    >
                        <span
                            style={{
                                height: hour.opened
                                    ? Math.max(10, (hour.opened * 100) / max) + "%"
                                    : 0,
                            }}
                        />
                        <span
                            style={{
                                height: hour.resolved
                                    ? Math.max(10, (hour.resolved * 100) / max) + "%"
                                    : 0,
                            }}
                        />
                    </span>
                ))}
                {selected && (
                    <input
                        type="range"
                        min="0"
                        max={last}
                        value={cursor}
                        aria-label="Recorded incidents by hour"
                        aria-valuetext={`${windowLabel}, ${selected.opened} opened, ${selected.resolved} resolved`}
                        onChange={(e) => setIndex(e.currentTarget.valueAsNumber)}
                        onPointerMove={(e) => {
                            if (e.pointerType !== "mouse" || e.buttons) return;
                            const box = e.currentTarget.getBoundingClientRect();
                            setIndex(
                                Math.min(
                                    last,
                                    Math.max(
                                        0,
                                        Math.floor(
                                            ((e.clientX - box.left) / box.width) *
                                                hours.length
                                        )
                                    )
                                )
                            );
                        }}
                        onFocus={() => setFocus(true)}
                        onBlur={() => {
                            setIndex(undefined);
                            setFocus(false);
                        }}
                        onPointerLeave={() => {
                            if (!focus) setIndex(undefined);
                        }}
                        onKeyDown={(e) => {
                            if (e.key === "Escape") e.currentTarget.blur();
                        }}
                    />
                )}
            </div>
        </div>
    );
}
