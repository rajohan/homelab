import { formatChartInterval, formatDateTimeParts, IntervalTrack } from "@homelab/ui";
import { ArrowDownLeft, ArrowUpRight, ChartNoAxesColumn } from "lucide-react";
import { useState } from "react";

import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { IncidentHourPanel } from "./IncidentHourPanel";
import type { IncidentHour, IncidentTransition } from "./incidentQueries";

function interval(hour: IncidentHour, compact = false) {
    const start = Date.parse(hour.start);
    const end = start + 3_600_000;
    if (!compact) return formatChartInterval({ start, end }, "full");
    // Keep the plot stationary across midnight. Retain the offsets for the repeated hour.
    const from = formatDateTimeParts(start)[1].slice(0, 5);
    const to = formatDateTimeParts(end)[1].slice(0, 5);
    return from === to ? formatChartInterval({ start, end }, "time") : from + "–" + to;
}

/** Inspect a rolling hour without changing the search, order or filters on the current feed.
 * @param props - Openings and resolutions, ordered from oldest to newest.
 * @returns Hourly bars and a drill-down anchored to the observation the operator picked.
 */
export function IncidentActivity({
    hours,
}: {
    readonly hours: readonly IncidentHour[] | null | undefined;
}) {
    const [hovered, setHovered] = useState<number | null>(null);
    const [selection, select] = useInspectorSelection<{
        hours: readonly IncidentHour[];
        index: number;
        visit: number;
        kind: IncidentTransition["kind"];
    }>();
    // A refresh shifts the boundaries of all 24 hours. Keep the plot and the open panel in sync.
    const series = selection?.hours ?? hours;
    if (!series?.length) return null;
    const current = series[hovered ?? selection?.index ?? -1];
    const max = Math.max(1, ...series.flatMap((h) => [h.opened, h.resolved]));
    const total = (key: IncidentTransition["kind"]) =>
        series.reduce((sum, h) => sum + h[key], 0);
    const height = (count: number) =>
        count ? Math.max(10, (count * 100) / max) + "%" : 0;
    const selected = selection && series[selection.index];
    return (
        <div className="incident-activity">
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-primary-300 tabular-nums">
                <span className="me-auto inline-flex items-center gap-1.5 font-medium text-primary-100">
                    <ChartNoAxesColumn size={15} aria-hidden="true" />
                    {current ? interval(current, true) : "Last 24h"}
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
            <IntervalTrack
                className="incident-plot"
                label="Recorded incidents by hour"
                items={series}
                selected={selection?.index ?? null}
                hovered={hovered}
                onPreview={setHovered}
                describe={(hour) =>
                    interval(hour) +
                    ", " +
                    hour.opened +
                    " opened, " +
                    hour.resolved +
                    " resolved"
                }
                onOpen={(index, lower) => {
                    const hour = series[index];
                    if (!hour) return;
                    const resolved = hour.resolved > 0 && (lower || !hour.opened);
                    select({
                        hours: series,
                        index,
                        // Reopening the same hour also returns from a nested occurrence.
                        visit: (selection?.visit ?? 0) + 1,
                        kind: resolved ? "resolved" : "opened",
                    });
                }}
            >
                {(hour) => (
                    <span aria-hidden="true" className="incident-hour">
                        <span style={{ height: height(hour.opened) }} />
                        <span style={{ height: height(hour.resolved) }} />
                    </span>
                )}
            </IntervalTrack>
            {selection && selected && (
                <IncidentHourPanel
                    key={selection.visit}
                    hour={selected}
                    description={interval(selected)}
                    initial={selection.kind}
                    onClose={() => select(undefined)}
                />
            )}
        </div>
    );
}
