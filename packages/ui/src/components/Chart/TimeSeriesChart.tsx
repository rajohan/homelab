import { type MouseEvent, useId, useLayoutEffect, useRef, useState } from "react";

import { formatDateTime, formatDateTimeParts } from "../../lib/formatDateTime";
import { formatMetric, type MetricUnit } from "../../lib/formatMetric";
import { Timestamp } from "../Inventory/Timestamp";
import { chartData, type ChartSeries, pathsForSeries } from "./chartData";
import { chartValueAxis } from "./chartValueAxis";

const colors = ["var(--chart-accent)", "#34d399", "#c084fc", "#fbbf24"];

function offset(at: number, size: number, room: number) {
    const gap = 10;
    if (at + gap + size <= room) return at + gap;
    if (at - gap >= size) return at - gap - size;
    // Neither side fits on a narrow or short plot. Use the side with more space.
    return at > room / 2 ? 0 : Math.max(0, room - size);
}

function place(card: HTMLDivElement, anchor: { x: number; y: number }) {
    const plot = card.parentElement;
    if (!plot) return;
    const width = plot.clientWidth;
    const height = plot.clientHeight;
    const left = offset(width * anchor.x, card.offsetWidth, width);
    const top = offset(height * anchor.y, card.offsetHeight, height);
    card.style.translate = left + "px " + top + "px";
}

/**
 * Render shared accessible time-series charts with consistent units, tooltips and gap handling.
 * @returns A bounded responsive chart or an explicit no-data state.
 */
export function TimeSeriesChart({
    label,
    series,
    unit,
    compact = false,
    fill = false,
    capacityKey,
    scale,
}: {
    /** Shared value and timestamp bounds for comparing series clipped to the same window. */
    readonly scale?: ReturnType<typeof chartValueAxis> & {
        readonly start: number;
        readonly end: number;
    };
    /** Use the remaining height of a column, with room for the axes on small screens. */
    readonly fill?: boolean;
    readonly compact?: boolean;
    readonly label: string;
    readonly series: readonly ChartSeries[];
    readonly unit: MetricUnit;
    readonly capacityKey?: string | undefined;
}) {
    const gradient = useId();
    const [time, setTime] = useState<number>();
    const readout = useRef<HTMLDivElement>(null);
    const anchor = useRef({ x: 0, y: 0 });
    const rows = chartData(series);
    const earliest = rows[0]?.time ?? 0;
    const latest = rows.at(-1)?.time ?? earliest;
    const first = scale?.start ?? earliest;
    const last = scale?.end ?? latest;
    const fixed = compact ? "h-48" : "h-64";
    const height = fill ? "min-h-44 flex-1" : fixed;
    const { ticks, minimum, maximum } =
        scale ?? chartValueAxis(series, unit, capacityKey);
    const index = time === undefined ? -1 : rows.findIndex((row) => row.time === time);
    const active = rows[index];
    const inspecting = active !== undefined;
    useLayoutEffect(() => {
        const card = readout.current;
        if (!card?.parentElement) return;
        const positionCard = () => place(card, anchor.current);
        positionCard();
        const resize = new ResizeObserver(positionCard);
        resize.observe(card.parentElement);
        resize.observe(card);
        return () => resize.disconnect();
    }, [inspecting]);
    // Shared ticks may come entirely from a different host.
    if (
        ticks.length === 0 ||
        (scale &&
            !series.some(({ points }) =>
                points.some(({ value }) => Number.isFinite(value))
            ))
    )
        return (
            <p
                className={`flex items-center justify-center rounded-lg border border-primary-700 bg-surface-empty p-4 text-sm text-primary-400 ${height}`}
            >
                No measurements for this time range.
            </p>
        );
    const x = (stamp: number) =>
        last === first ? 50 : (100 * (stamp - first)) / (last - first);
    const y = (value: number) => (100 * (maximum - value)) / (maximum - minimum);
    const area = compact && series.length === 1;
    const position = x(active?.time ?? first);
    const stamps = [first, (first + last) / 2, last];
    const describe = (stamp: number) => {
        const [day, clock] = formatDateTimeParts(stamp);
        if (last - first === 86_400_000) return day.slice(0, 5) + " " + clock.slice(0, 5);
        return last - first > 86_400_000 ? day : clock;
    };
    const values = series.map(
        (entry) => entry.label + " " + formatMetric(active?.[entry.key], unit)
    );
    // Follow the pointer between samples without rebuilding chart paths on every pixel.
    function select(stamp: number, horizontal = x(stamp) / 100, vertical = 0) {
        anchor.current = { x: horizontal, y: vertical };
        if (readout.current) place(readout.current, anchor.current);
        setTime(stamp);
    }
    function inspect(event: MouseEvent<HTMLInputElement>) {
        const rect = event.currentTarget.getBoundingClientRect();
        if (!rect.width || !rect.height) return;
        const horizontal = Math.min(
            1,
            Math.max(0, (event.clientX - rect.left) / rect.width)
        );
        const vertical = Math.min(
            1,
            Math.max(0, (event.clientY - rect.top) / rect.height)
        );
        const stamp = first + horizontal * (last - first);
        // Leave uncovered time empty. Keep isolated end points reachable by pointer.
        const tolerance = (5 / rect.width) * (last - first);
        if (stamp < earliest - tolerance || stamp > latest + tolerance) {
            setTime(undefined);
            return;
        }
        let lo = 0,
            hi = rows.length - 1;
        while (lo < hi) {
            const mid = (lo + hi) >> 1;
            if ((rows[mid]?.time ?? 0) < stamp) lo = mid + 1;
            else hi = mid;
        }
        const before = rows[lo - 1]?.time;
        const after = rows[lo]?.time ?? last;
        select(
            typeof before === "number" && stamp - before < after - stamp ? before : after,
            horizontal,
            vertical
        );
    }
    return (
        <figure
            aria-label={label}
            className={`flex min-w-0 flex-col gap-2 text-xs tabular-nums time-series-chart ${height}`}
        >
            <div className="grid min-h-0 flex-1 grid-cols-[max-content_1fr] gap-x-2 pt-2 pr-1 pb-6">
                <div
                    aria-hidden="true"
                    className="relative flex flex-col-reverse justify-between text-right text-primary-400"
                >
                    {ticks.map((value) => (
                        <span key={value} className="h-0 leading-none">
                            <span className="inline-block -translate-y-1/2">
                                {formatMetric(value, unit)}
                            </span>
                        </span>
                    ))}
                </div>
                <div className="@container/plot relative min-w-0 touch-pan-y rounded-sm outline-offset-4 has-focus-visible:outline-2 has-focus-visible:outline-accent-300">
                    <input
                        type="range"
                        className="absolute inset-0 z-1 size-full cursor-default touch-pan-y opacity-0"
                        min={0}
                        max={Math.max(1, rows.length - 1)}
                        value={index < 0 ? rows.length - 1 : index}
                        onChange={(e) =>
                            select(rows[e.currentTarget.valueAsNumber]?.time ?? latest)
                        }
                        aria-label={label}
                        aria-valuetext={
                            active
                                ? formatDateTime(active.time) + ", " + values.join(", ")
                                : "Use arrow keys to inspect measurements"
                        }
                        onFocus={() => select(latest)}
                        onBlur={() => setTime(undefined)}
                        onPointerMove={inspect}
                        onClick={(e) => {
                            if (e.detail) inspect(e);
                        }}
                        onPointerLeave={(e) => {
                            if (
                                e.pointerType === "mouse" &&
                                !e.currentTarget.matches(":focus-visible")
                            )
                                setTime(undefined);
                        }}
                        onKeyDown={(e) => {
                            if (e.key === "Escape" && inspecting) {
                                e.preventDefault();
                                setTime(undefined);
                                return;
                            }
                            const start = index < 0 ? rows.length - 1 : index;
                            const move: Record<string, number> = {
                                ArrowLeft: start - 1,
                                ArrowDown: start - 1,
                                ArrowRight: start + 1,
                                ArrowUp: start + 1,
                                Home: 0,
                                End: rows.length - 1,
                                PageDown: start - 10,
                                PageUp: start + 10,
                            };
                            const next = move[e.key];
                            if (next === undefined) return;
                            e.preventDefault();
                            select(
                                rows[Math.min(rows.length - 1, Math.max(0, next))]
                                    ?.time ?? last
                            );
                        }}
                    />
                    <svg
                        width="100%"
                        height="100%"
                        aria-hidden="true"
                        className="absolute inset-0 overflow-visible"
                    >
                        <defs>
                            <linearGradient id={gradient} x1="0" y1="0" x2="0" y2="1">
                                <stop stopColor="var(--chart-accent)" stopOpacity=".24" />
                                <stop
                                    offset="1"
                                    stopColor="var(--chart-accent)"
                                    stopOpacity=".015"
                                />
                            </linearGradient>
                        </defs>
                        {ticks.map((value) => (
                            <line
                                key={value}
                                y1={y(value) + "%"}
                                y2={y(value) + "%"}
                                x2="100%"
                                stroke="var(--chart-border)"
                                strokeDasharray="3 4"
                            />
                        ))}
                        {series.map((item, i) => {
                            const { line, shade, dots } = pathsForSeries(
                                rows,
                                item.key,
                                x,
                                y
                            );
                            const stroke = colors[i % colors.length];
                            const value = active?.[item.key];
                            return (
                                <g key={item.key}>
                                    <svg
                                        width="100%"
                                        height="100%"
                                        viewBox="0 0 100 100"
                                        preserveAspectRatio="none"
                                        overflow="visible"
                                    >
                                        {area && (
                                            <path
                                                d={shade}
                                                fill={"url(#" + gradient + ")"}
                                            />
                                        )}
                                        <path
                                            d={line}
                                            fill="none"
                                            stroke={stroke}
                                            strokeWidth="2"
                                            strokeLinejoin="round"
                                            vectorEffect="non-scaling-stroke"
                                        />
                                    </svg>
                                    {dots.map((dot) => (
                                        <circle
                                            key={dot.x}
                                            cx={dot.x + "%"}
                                            cy={dot.y + "%"}
                                            r="3"
                                            fill={stroke}
                                        />
                                    ))}
                                    {typeof value === "number" && (
                                        <circle
                                            cx={position + "%"}
                                            cy={y(value) + "%"}
                                            r="4"
                                            stroke="var(--chart-surface)"
                                            strokeWidth="2"
                                            fill={stroke}
                                        />
                                    )}
                                </g>
                            );
                        })}
                    </svg>
                    <div
                        aria-hidden="true"
                        className="absolute top-full mt-2 flex w-full justify-between text-[11px] text-primary-400"
                    >
                        {last === first ? (
                            <span className="mx-auto">{describe(first)}</span>
                        ) : (
                            stamps.map((stamp, i) => (
                                <span
                                    key={stamp}
                                    className={
                                        [
                                            "",
                                            "hidden @min-[18rem]/plot:block",
                                            "hidden @min-[10rem]/plot:block",
                                        ][i]
                                    }
                                >
                                    {describe(stamp)}
                                </span>
                            ))
                        )}
                    </div>
                    {active && (
                        <>
                            <div
                                className="pointer-events-none absolute inset-y-0 border-l border-primary-400/60"
                                style={{ left: position + "%" }}
                            />
                            <div
                                ref={readout}
                                aria-hidden="true"
                                className="pointer-events-none absolute top-0 left-0 z-10 w-max max-w-full rounded-lg border border-primary-600 bg-surface-panel p-2 shadow-lg shadow-black/25"
                            >
                                <div className="mb-1 text-primary-400">
                                    <Timestamp value={active.time} />
                                </div>
                                {values.map((entry, i) => (
                                    <div
                                        key={series[i]?.key}
                                        className="wrap-anywhere"
                                        style={{ color: colors[i % colors.length] }}
                                    >
                                        {entry}
                                    </div>
                                ))}
                            </div>
                        </>
                    )}
                </div>
            </div>
            {!area && (
                <figcaption className="flex flex-wrap justify-center gap-x-4 gap-y-1 text-primary-300">
                    {series.map((item, i) => (
                        <span key={item.key} className="flex items-center gap-1.5">
                            <span
                                className="size-2 rounded-full"
                                style={{ backgroundColor: colors[i % colors.length] }}
                            />
                            {item.label}
                        </span>
                    ))}
                </figcaption>
            )}
        </figure>
    );
}
