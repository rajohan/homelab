export interface ChartSeries {
    readonly key: string;
    readonly label: string;
    readonly points: readonly { readonly time: number; readonly value: number | null }[];
}

/**
 * Align independent series by timestamp, retaining null gaps between samples.
 * @param series - Bounded, already downsampled historical measurements.
 * @returns Ordered rows consumed by chart renderers.
 */
export function chartData(series: readonly ChartSeries[]) {
    type Row = { time: number } & Record<string, number | null>;
    const rows = new Map<number, Row>();
    const empty = Object.fromEntries(series.map(({ key }) => [key, null]));
    for (const entry of series) {
        for (const { time, value } of entry.points) {
            const row: Row = rows.get(time) ?? { time, ...empty };
            row[entry.key] = value;
            rows.set(time, row);
        }
    }
    return [...rows.values()].toSorted((a, b) => a.time - b.time);
}

/** Trace each continuous run independently. A single reading gets a dot.
 * @param rows - Aligned measurements ordered by timestamp.
 * @param key - Selected measurement name.
 * @param x - Project an instant into the plot width in percent.
 * @param y - Project a measurement into the plot height in percent.
 * @returns Line and area paths plus any isolated points.
 */
export function pathsForSeries(
    rows: ReturnType<typeof chartData>,
    key: string,
    x: (time: number) => number,
    y: (value: number) => number
) {
    let line = "",
        shade = "",
        run = "",
        left = 0,
        right = 0,
        top = 0;
    const dots: { x: number; y: number }[] = [];
    function finish() {
        if (!run) return;
        if (left === right) dots.push({ x: left, y: top });
        else {
            line += run;
            shade += run + "L" + right + " 100H" + left + "Z";
        }
        run = "";
    }
    for (const row of rows) {
        const value = row[key];
        if (typeof value !== "number" || !Number.isFinite(value)) {
            finish();
            continue;
        }
        right = x(row.time);
        top = y(value);
        if (!run) left = right;
        run += (run ? "L" : "M") + right + " " + top;
    }
    finish();
    return { line, shade, dots };
}
