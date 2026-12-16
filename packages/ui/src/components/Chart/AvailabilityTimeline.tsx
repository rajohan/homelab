import type { ResourceAvailability } from "@homelab/contracts/infrastructure";
import { useId, useRef, useState } from "react";

import { formatDateTimeParts } from "../../lib/formatDateTime";
import { Notice } from "../Alert/Notice";
import { ChoiceBar } from "../Select/ChoiceBar";
import {
    availabilityDuration,
    availabilityGaps,
    availabilityInterval,
    type AvailabilityPeriod,
    availabilityRanges,
    availabilitySummary,
    availabilityTimeParts,
} from "./availability";
import { AvailabilityGaps } from "./AvailabilityGaps";

const states = {
    up: { label: "Up", mark: "h-7 bg-emerald-400" },
    minor: { label: "Minor downtime", mark: "h-6 bg-amber-300" },
    moderate: { label: "Moderate downtime", mark: "h-5 bg-orange-400" },
    down: {
        label: "Major downtime",
        mark: "h-4 rounded-b-none bg-rose-400",
    },
    missed: {
        label: "Missed",
        mark: "h-4 border border-amber-300 bg-amber-300/20",
    },
    unknown: {
        label: "No data",
        mark: "h-1.5 bg-primary-400",
    },
} as const;

function intervalState({
    up,
    down,
    failed,
    missed,
    unknown,
}: ReturnType<typeof availabilitySummary>["totals"]) {
    if (up + down === 0 || (unknown > 0 && down === 0)) return states.unknown;
    if (missed > 0 && !failed) return states.missed;
    if (down === 0) return states.up;
    const fraction = down / (up + down);
    if (fraction < 0.01) return states.minor;
    if (fraction < 0.1) return states.moderate;
    return states.down;
}

const readings = {
    up: { label: "Up", color: "bg-emerald-400" },
    down: { label: "Down", color: "bg-rose-400" },
    missed: { label: "No signal", color: "bg-amber-300" },
    unknown: { label: "No data", color: "bg-primary-400" },
};

function currentReading(sample: string | undefined, expected: boolean) {
    if (sample === "1") return readings.up;
    if (sample === "0") return readings.down;
    return expected ? readings.missed : readings.unknown;
}

function timeLabel(ms: number, showDate: boolean) {
    const [date, time] = availabilityTimeParts(ms);
    return (showDate ? date + " " : "") + time;
}

function latestDowntimeLabel(
    interval: { start: number; end: number; missed: number },
    recentMinutes: string,
    capturedAt: number
) {
    const last = Math.max(
        recentMinutes.lastIndexOf("0"),
        interval.missed > 0 ? recentMinutes.lastIndexOf("?") : -1
    );
    if (last >= 0) {
        const at = capturedAt - (recentMinutes.length - 1 - last) * 60_000;
        if (at > interval.start && at <= interval.end) return timeLabel(at, true);
    }
    // Older buckets contain totals, so only their date range is known to the client.
    return availabilityInterval(interval, "dates");
}

const percent = new Intl.NumberFormat(undefined, {
    style: "percent",
    maximumFractionDigits: 2,
});
function ratio(value: number, total: number) {
    if (!total) return "—";
    if (value > 0 && value / total < 0.0001) return "<" + percent.format(0.0001);
    if (value < total && value / total > 0.9999) return ">" + percent.format(0.9999);
    return percent.format(value / total);
}

function intervalKey(key: string, index: number, count: number) {
    const page = Math.max(1, Math.round(count / 10));
    const positions: Readonly<Record<string, number>> = {
        Home: 0,
        End: count - 1,
        ArrowLeft: index - 1,
        ArrowDown: index - 1,
        ArrowRight: index + 1,
        ArrowUp: index + 1,
        PageDown: index - page,
        PageUp: index + page,
    };
    const next = positions[key];
    return typeof next === "number" ? Math.min(count - 1, Math.max(0, next)) : null;
}

/** Show the selected period’s measured uptime and its chronological intervals together.
 * @param props - Tracking start, timestamp, recent minute checks and long-range counts for one resource.
 * @returns An interactive timeline with a period selector and inspectable intervals.
 */
export function AvailabilityTimeline({
    history,
    period,
    breakdown = "latest",
}: {
    readonly history: ResourceAvailability;
    readonly period?: AvailabilityPeriod | undefined;
    readonly breakdown?: "latest" | "list" | "summary";
}) {
    const { capturedAt, recentMinutes } = history;
    const trackRef = useRef<HTMLFieldSetElement>(null);
    const detailsId = useId();
    const [focusIndex, setFocusIndex] = useState<number | null>(null);
    const [localRange, setRange] = useState<AvailabilityPeriod>("day");
    const range = period ?? localRange;
    const [selected, setSelected] = useState<number | null>(null);
    const [hovered, setHovered] = useState<number | null>(null);
    const summary = availabilitySummary(history, range);
    const { window, first, end, long, totals } = summary;
    const buckets = summary.intervals.map((row) => ({
        ...row,
        state: intervalState(row),
    }));
    const stateName = (state: (typeof states)[keyof typeof states]) =>
        window.size === 1 && state === states.down ? "Down" : state.label;
    const uptime = totals.unknown > 0 ? "—" : ratio(totals.up, totals.expected);
    const gaps = breakdown === "latest" ? [] : availabilityGaps(summary);
    const current = currentReading(
        recentMinutes.at(-1),
        totals.expected > 0 && !history.monitorUnavailable
    );
    const index = Math.min(hovered ?? selected ?? buckets.length - 1, buckets.length - 1);
    const active = buckets[index];
    const showDate =
        range !== "hour" ||
        new Date(first).toDateString() !== new Date(end).toDateString();
    const interval = active
        ? availabilityInterval(active, showDate ? "full" : "time")
        : "";
    const details = active
        ? [
              active.unknown === 0 &&
                  active.up + active.down > 0 &&
                  ratio(active.up, active.up + active.down) + " uptime",
              active.up && active.up + " min up",
              active.failed && active.failed + " min failed",
              active.missed && active.missed + " min missed",
              active.unknown && active.unknown + " min without data",
              active.before && active.before + " min before tracking",
          ]
              .filter(Boolean)
              .join(" · ")
        : "";
    const inspecting = hovered !== null || selected !== null;
    const lastDown = buckets.findLastIndex((bucket) => bucket.down > 0);
    const downInterval = buckets[lastDown];
    function focusInterval(i: number) {
        const button = trackRef.current?.elements.item(i);
        if (button instanceof HTMLButtonElement) button.focus({ preventScroll: true });
    }
    function inspectInterval(i: number) {
        focusInterval(i);
        setFocusIndex(i);
        setHovered(null);
        setSelected(i);
        trackRef.current?.scrollIntoView({ block: "nearest" });
    }
    function intervalAt(clientX: number) {
        const rect = trackRef.current!.getBoundingClientRect();
        return Math.max(
            0,
            Math.min(
                buckets.length - 1,
                Math.floor(((clientX - rect.left) / rect.width) * buckets.length)
            )
        );
    }
    const axisLabel = (ms: number) =>
        long ? formatDateTimeParts(ms)[0] : timeLabel(ms, showDate);
    return (
        <section
            aria-label="Availability timeline"
            className="@container/timeline min-w-0 rounded-xl border border-primary-700 bg-surface-card p-3 sm:p-4"
        >
            <div className="@container/status flex flex-wrap items-center gap-x-3 gap-y-2">
                <div
                    className={
                        "flex min-w-0 flex-wrap items-center gap-x-3 gap-y-2 " +
                        (period ? "w-full justify-between" : "")
                    }
                >
                    <p className="inline-flex flex-wrap items-baseline gap-x-1.5 gap-y-1 leading-tight">
                        <strong
                            className={
                                period
                                    ? "text-2xl font-semibold tracking-tight text-primary-50 tabular-nums @min-[23rem]/timeline:text-3xl"
                                    : "text-xl font-semibold tracking-tight text-primary-50 tabular-nums"
                            }
                        >
                            {uptime}
                        </strong>
                        <span className="text-sm text-primary-300">uptime</span>
                    </p>
                    <span
                        title={"Last minute check · " + timeLabel(end, true)}
                        className="inline-flex flex-wrap items-center gap-1.5 text-sm font-medium text-primary-100"
                    >
                        <span
                            aria-hidden="true"
                            className={"size-2 rounded-full " + current.color}
                        />
                        {current.label}
                        <time
                            dateTime={capturedAt}
                            className="text-xs font-normal text-primary-400 tabular-nums"
                        >
                            at {timeLabel(end, false)}
                        </time>
                    </span>
                </div>
                {!period && (
                    <div className="ms-auto min-w-0 flex-[1_1_11rem] @min-[27rem]/status:max-w-60 [&_button]:px-1">
                        <ChoiceBar
                            fullWidth
                            label="Status history range"
                            value={range}
                            options={availabilityRanges}
                            onChange={(value) => {
                                setRange(value);
                                setFocusIndex(null);
                                setSelected(null);
                                setHovered(null);
                            }}
                        />
                    </div>
                )}
            </div>
            {active ? (
                <>
                    <fieldset
                        ref={trackRef}
                        aria-label="Inspect status intervals"
                        className="isolate mt-3 flex h-11 min-w-0"
                        onPointerLeave={() => setHovered(null)}
                        onPointerCancel={() => setHovered(null)}
                    >
                        {buckets.map((bucket, i) => (
                            <button
                                key={i}
                                type="button"
                                aria-label={
                                    availabilityInterval(
                                        bucket,
                                        showDate ? "full" : "time"
                                    ) +
                                    " · " +
                                    stateName(bucket.state)
                                }
                                aria-pressed={selected === i}
                                aria-describedby={
                                    inspecting && i === index ? detailsId : undefined
                                }
                                tabIndex={
                                    i === (selected ?? focusIndex ?? buckets.length - 1)
                                        ? 0
                                        : -1
                                }
                                className={
                                    "group flex h-full min-w-0 flex-1 cursor-pointer touch-pan-y items-center px-[0.5px] select-none focus-visible:outline-none sm:px-px" +
                                    (inspecting && i === index ? " z-10" : "")
                                }
                                onFocus={(event) => {
                                    setFocusIndex(i);
                                    if (event.currentTarget.matches(":focus-visible"))
                                        setHovered(i);
                                }}
                                onBlur={() => setHovered(null)}
                                onPointerEnter={(event) => {
                                    if (
                                        selected === null &&
                                        event.pointerType === "mouse" &&
                                        !event.buttons
                                    )
                                        setHovered(i);
                                }}
                                onPointerDown={(event) => {
                                    if (event.isPrimary && event.button === 0)
                                        event.currentTarget.setPointerCapture(
                                            event.pointerId
                                        );
                                }}
                                onPointerMove={(event) => {
                                    if (
                                        event.buttons === 1 &&
                                        event.currentTarget.hasPointerCapture(
                                            event.pointerId
                                        )
                                    )
                                        setHovered(intervalAt(event.clientX));
                                }}
                                onClick={(event) => {
                                    const target = event.detail
                                        ? intervalAt(event.clientX)
                                        : i;
                                    if (target !== i) focusInterval(target);
                                    setFocusIndex(target);
                                    setSelected((previous) =>
                                        previous === target && target === i
                                            ? null
                                            : target
                                    );
                                    setHovered(null);
                                }}
                                onKeyDown={(event) => {
                                    if (event.key === "Escape" && selected !== null) {
                                        event.preventDefault();
                                        event.stopPropagation();
                                        setSelected(null);
                                        setHovered(null);
                                        return;
                                    }
                                    const next = intervalKey(
                                        event.key,
                                        i,
                                        buckets.length
                                    );
                                    if (next === null) return;
                                    event.preventDefault();
                                    focusInterval(next);
                                    setHovered(next);
                                    if (selected !== null) setSelected(next);
                                }}
                            >
                                <span
                                    aria-hidden="true"
                                    className={
                                        "pointer-events-none w-full rounded-sm group-focus-visible:ring-1 group-focus-visible:ring-primary-400 " +
                                        bucket.state.mark +
                                        (inspecting && i === index
                                            ? " outline-2 outline-offset-1 outline-primary-50"
                                            : "")
                                    }
                                />
                            </button>
                        ))}
                    </fieldset>
                    <div className="flex flex-wrap justify-between gap-x-2 text-xs text-primary-400 tabular-nums">
                        <time dateTime={new Date(first).toISOString()}>
                            {axisLabel(first)}
                        </time>
                        <time dateTime={capturedAt}>{axisLabel(end)}</time>
                    </div>
                    <div className="mt-3 space-y-3 border-t border-primary-700 pt-3 text-xs">
                        <dl
                            data-ui="availability-stats"
                            className="grid grid-cols-3 items-start gap-x-2 tabular-nums"
                        >
                            {[
                                {
                                    label: "Up",
                                    value: totals.up,
                                    tone: "text-emerald-300",
                                },
                                {
                                    label: "Failed",
                                    value: totals.failed,
                                    tone: "text-rose-300",
                                },
                                history.monitorUnavailable
                                    ? {
                                          label: "Unknown",
                                          value: totals.unknown,
                                          tone: "text-primary-200",
                                      }
                                    : {
                                          label: "Missed",
                                          value: totals.missed,
                                          tone: "text-amber-300",
                                      },
                            ].map((item) => (
                                <div
                                    key={item.label}
                                    className="grid min-w-0 gap-1 border-s border-primary-700 ps-2 wrap-anywhere first:border-0 first:ps-0 @min-[25rem]/timeline:ps-4"
                                >
                                    <dt className="text-primary-300">{item.label}</dt>
                                    <dd
                                        className={
                                            "text-sm font-semibold tracking-tight @min-[23rem]/timeline:text-lg " +
                                            (item.value > 0
                                                ? item.tone
                                                : "text-primary-300")
                                        }
                                    >
                                        {totals.expected > 0
                                            ? availabilityDuration(item.value)
                                            : "—"}
                                    </dd>
                                </div>
                            ))}
                        </dl>
                        <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-primary-300">
                            {(window.size === 1
                                ? [states.up, states.down, states.missed, states.unknown]
                                : Object.values(states)
                            ).map((state) => (
                                <span
                                    key={state.label}
                                    className="inline-flex items-center gap-1.5"
                                >
                                    <span
                                        aria-hidden="true"
                                        className={
                                            "w-1.5 rounded-sm " +
                                            state.mark +
                                            " max-h-2.5"
                                        }
                                    />
                                    {stateName(state)}
                                </span>
                            ))}
                        </div>
                        <div className="flex min-w-0 flex-wrap items-center justify-between gap-x-3 gap-y-2 leading-relaxed">
                            <div className="grid min-w-0 flex-1 basis-52">
                                <span
                                    className={
                                        "col-start-1 row-start-1 wrap-anywhere text-primary-400 " +
                                        (inspecting ? "invisible" : "")
                                    }
                                >
                                    Up when · {history.measure}
                                </span>
                                {inspecting && (
                                    <span
                                        id={detailsId}
                                        className="col-start-1 row-start-1 self-center text-primary-200 tabular-nums"
                                    >
                                        {interval} · {details}
                                    </span>
                                )}
                            </div>
                            {breakdown === "latest" && downInterval && (
                                <button
                                    type="button"
                                    className="min-h-7 rounded text-left text-accent-300 hover:text-link-hover"
                                    onClick={() => inspectInterval(lastDown)}
                                >
                                    {downInterval.state === states.missed
                                        ? "Latest gap"
                                        : "Latest downtime"}{" "}
                                    ·{" "}
                                    {latestDowntimeLabel(
                                        downInterval,
                                        recentMinutes,
                                        end
                                    )}
                                </button>
                            )}
                        </div>
                        {history.monitorUnavailable && (
                            <Notice tone="warning">
                                Monitoring unavailable. Showing archived data.
                            </Notice>
                        )}
                        {gaps.length > 0 && (
                            <AvailabilityGaps
                                key={range}
                                compact={breakdown === "summary"}
                                rows={gaps}
                                size={window.size}
                                onInspect={inspectInterval}
                            />
                        )}
                    </div>
                </>
            ) : (
                <p className="mt-3 text-sm text-primary-400">
                    Interval history unavailable for this period.
                </p>
            )}
        </section>
    );
}
