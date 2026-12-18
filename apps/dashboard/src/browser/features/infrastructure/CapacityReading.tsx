import {
    Badge,
    BreakableName,
    formatMetric,
    TimeSeriesChart,
    utilization,
} from "@homelab/ui";
import { ArrowDownRight, ArrowUpRight, ChevronDown, Minus } from "lucide-react";
import { useId, useLayoutEffect, useRef, useState } from "react";

import { resourceLabel, storageTypeLabel } from "../operations/resourceLabel";
import { AskMira } from "../operator/AskMira";
import type { CapacityGroup, CapacityResource } from "./CapacityForecast";

const states = {
    growing: "Growing",
    shrinking: "Shrinking",
    stable: "Steady",
    collecting: "Collecting",
    variable: "Variable",
    unavailable: "Unavailable",
};

function pace(value: number | null) {
    if (value === null) return "No reliable rate";
    if (value === 0) return "No net growth";
    return (value > 0 ? "+" : "−") + formatMetric(Math.abs(value), "bytes") + "/day";
}

function outlook({ current, trend }: CapacityResource, group: CapacityGroup) {
    if (!current) return "No current reading. Older samples are shown for context.";
    if (current.available === 0) return "No available space remains at this limit.";
    const { direction, observations, daysToLimit: days } = trend;
    if (direction === "collecting")
        return "A forecast needs seven readings with consistent limits and recent coverage.";
    if (direction === "variable")
        return "Recent growth differs from the longer trend. There is no reliable estimate yet.";
    if (direction === "stable" || direction === "shrinking")
        return "No sustained increase in the measured period.";
    if (group === "databases") return "This database has no individual capacity limit.";
    if (days === null) return "The current pace would leave space for more than a year.";
    return `At this pace, the limit could be reached in ${days === 1 ? "a day or less" : `about ${days} days`}, based on ${observations} daily readings.`;
}

/** Show an observed series separately from its conditional estimate.
 * @param props - A resource, its observation time, source and optional single-pool layout.
 * @returns A comparison row with expandable history or the chart for an open pool.
 */
export function CapacityReading({
    item,
    group,
    at,
    inline,
}: {
    readonly item: CapacityResource;
    readonly group: CapacityGroup;
    readonly at: string;
    readonly inline: boolean;
}) {
    const id = useId();
    const [expanded, setExpanded] = useState(false);
    const { current, trend, history } = item;
    const { bytesPerDay: rate, daysToLimit: days } = trend;
    const percent = utilization(current?.used ?? null, current?.limit ?? null);
    const urgent = current?.available === 0;
    const warning =
        (percent !== null && percent >= (group === "dumps" ? 80 : 90)) ||
        (days !== null && days <= 30);
    const estimate =
        days === null
            ? states[trend.direction]
            : `≈ ${days}${days === 1 ? " day" : " days"}`;
    const label = urgent ? "At limit" : estimate;
    const tone = days === null ? "neutral" : "info";
    const available = current?.available ?? null;
    const displayName =
        group === "filesystems"
            ? item.name
            : resourceLabel(item.name.replaceAll("_", " "));
    const detail = group === "pools" ? storageTypeLabel(item.detail) : item.detail;
    const host = resourceLabel(item.host);
    const summary =
        item.name === "set" && group === "dumps" ? host : host + " · " + detail;
    const title = group === "dumps" && item.name === "set" ? "Complete set" : displayName;
    const names = useRef<HTMLSpanElement>(null);
    const [clipped, setClipped] = useState(false);
    useLayoutEffect(() => {
        const node = names.current;
        if (!node || !expanded) return;
        const check = () =>
            setClipped(
                [...node.children].some(
                    (part) =>
                        part.scrollHeight > part.clientHeight + 1 ||
                        part.scrollWidth > part.clientWidth + 1
                )
            );
        const observer = new ResizeObserver(check);
        observer.observe(node);
        check();
        return () => observer.disconnect();
    }, [expanded, title, summary]);
    const Rate = {
        growing: ArrowUpRight,
        shrinking: ArrowDownRight,
        collecting: Minus,
        variable: Minus,
        stable: Minus,
        unavailable: Minus,
    }[trend.direction];
    const normal = { color: "text-teal-300", tone } as const;
    const caution = warning
        ? ({ color: "text-amber-300", tone: "warning" } as const)
        : normal;
    const status = urgent
        ? ({ color: "text-red-400", tone: "danger" } as const)
        : caution;
    const headroom =
        available === null
            ? "Daily measurements"
            : formatMetric(available, "bytes") + " available";
    const badge = (
        <Badge tone={status.tone} className="self-start">
            {label}
        </Badge>
    );
    const change = (
        <span className="inline-flex items-center gap-1 text-xs text-primary-300 tabular-nums">
            <Rate size={14} aria-hidden="true" />
            {pace(rate)}
        </span>
    );
    const end = Date.parse(at);
    const points = (inline || expanded ? history : []).map((value, index) => ({
        time: end - (history.length - 1 - index) * 86_400_000,
        value,
    }));
    return (
        <div
            className={
                inline
                    ? "space-y-3"
                    : "overflow-clip rounded-xl border border-primary-700 bg-primary-900"
            }
        >
            {!inline && (
                <button
                    type="button"
                    className="block w-full space-y-2.5 p-3.5 text-left text-sm transition-colors hover:bg-primary-800 focus-visible:outline-offset-[-3px] motion-reduce:transition-none"
                    onClick={() => setExpanded(!expanded)}
                    aria-expanded={expanded}
                    aria-controls={id}
                >
                    <span className="grid grid-cols-[minmax(0,1fr)_auto_auto] items-start gap-2">
                        <span ref={names} className="block min-w-0">
                            <span
                                className="line-clamp-2 font-medium wrap-anywhere text-primary-100"
                                title={item.name}
                            >
                                <BreakableName>{title}</BreakableName>
                            </span>
                            <span
                                className="block truncate text-xs leading-5 text-primary-400"
                                title={summary}
                            >
                                {summary}
                            </span>
                        </span>
                        {badge}
                        <ChevronDown
                            size={16}
                            aria-hidden="true"
                            className={`mt-1 shrink-0 text-primary-400 motion-safe:transition-transform ${expanded ? "rotate-180" : ""}`}
                        />
                    </span>
                    {current && (
                        <>
                            {percent !== null && (
                                <span
                                    className={`resource-track pool-track ${status.color}`}
                                    aria-hidden="true"
                                >
                                    <span
                                        style={{ width: Math.min(percent, 100) + "%" }}
                                    />
                                </span>
                            )}
                            <span className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 text-xs text-primary-400 tabular-nums">
                                <span>
                                    <span className="text-primary-100">
                                        {formatMetric(current.used, "bytes")}
                                    </span>
                                    {current.limit === null
                                        ? " used"
                                        : " of " + formatMetric(current.limit, "bytes")}
                                </span>
                                {change}
                            </span>
                        </>
                    )}
                </button>
            )}
            <div
                id={id}
                hidden={!inline && !expanded}
                className={
                    inline ? "" : "border-t border-primary-700 bg-surface-card p-3.5"
                }
            >
                {(inline || expanded) && (
                    <div className="space-y-3">
                        <div className="flex min-w-0 items-center justify-between gap-2">
                            <div className="flex min-w-0 flex-wrap items-center gap-2 text-xs text-primary-300">
                                {inline ? (
                                    <>
                                        {badge}
                                        {change}
                                    </>
                                ) : (
                                    headroom
                                )}
                            </div>
                            {!inline && (
                                <AskMira
                                    subject={{
                                        kind: "capacity",
                                        id: item.id,
                                        host: item.host,
                                        name: item.name,
                                        service: group,
                                        at,
                                        range: "28d",
                                        status: states[trend.direction],
                                    }}
                                />
                            )}
                        </div>
                        <TimeSeriesChart
                            compact
                            label={title + " · daily space used"}
                            series={[{ key: "size", label: "Used", points }]}
                            unit="bytes"
                        />
                        <p className="text-xs leading-5 text-primary-300">
                            {outlook(item, group)}
                        </p>
                        {!inline &&
                            (clipped ||
                                group === "databases" ||
                                (group === "dumps" && item.name !== "set")) && (
                                <p className="border-t border-primary-700 pt-3 text-xs leading-5 wrap-anywhere text-primary-400">
                                    <code className="block text-primary-200">
                                        {item.name}
                                    </code>
                                    {clipped && summary}
                                </p>
                            )}
                    </div>
                )}
            </div>
        </div>
    );
}
