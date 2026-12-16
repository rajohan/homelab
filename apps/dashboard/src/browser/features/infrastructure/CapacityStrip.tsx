import { formatMetric } from "@homelab/ui";
import type { MetricUnit } from "@homelab/ui";

const colors = {
    cpu: "text-accent-300",
    memory: "text-violet-300",
    storage: "text-teal-300",
    warning: "text-amber-300",
    critical: "text-rose-300",
};

/**
 * Present one capacity against its real limit, leaving the meter blank when unknown.
 * @param props - Raw reading, unit, utilization and optional denominator or source.
 * @returns A compact meter or a labeled gauge for a physical machine.
 */
export function CapacityStrip({
    label,
    tone,
    value,
    unit,
    percent,
    note,
    dial = false,
}: {
    readonly label: string;
    readonly tone: keyof typeof colors;
    readonly value: number | null;
    readonly unit: MetricUnit;
    readonly percent: number | null;
    readonly note?: string | undefined;
    readonly dial?: boolean;
}) {
    const reading = value === null ? "—" : formatMetric(value, unit);
    const amount =
        percent !== null && Number.isFinite(percent)
            ? Math.max(0, Math.min(100, percent))
            : null;
    const caption = <span className="text-xs font-medium text-primary-300">{label}</span>;
    return (
        <span
            className={
                dial
                    ? "@container/metric row-span-3 grid min-w-0 grid-cols-1 grid-rows-subgrid content-start items-start justify-items-center gap-1 text-center tabular-nums"
                    : "resource-meter @container/metric"
            }
        >
            {dial ? (
                <>
                    <span
                        className={
                            "relative grid aspect-square w-18 max-w-full place-items-center @min-[23rem]/dial:w-21 " +
                            colors[tone]
                        }
                    >
                        <svg
                            className="absolute inset-0 size-full -rotate-90"
                            viewBox="0 0 80 80"
                            fill="none"
                            strokeWidth="5"
                            aria-hidden="true"
                        >
                            <circle
                                cx="40"
                                cy="40"
                                r="36"
                                stroke="currentColor"
                                className="text-primary-700"
                            />
                            {amount !== null && amount > 0 && (
                                <circle
                                    cx="40"
                                    cy="40"
                                    r="36"
                                    pathLength="100"
                                    stroke="currentColor"
                                    className="motion-safe:transition-[stroke-dasharray] motion-safe:duration-500"
                                    strokeLinecap="round"
                                    strokeDasharray={`${amount} 100`}
                                />
                            )}
                        </svg>
                        <span className="text-sm font-semibold tracking-tight text-primary-50 @max-[17rem]/dial:text-xs @min-[23rem]/dial:text-base">
                            {amount === null ? "—" : formatMetric(percent, "percent")}
                        </span>
                    </span>
                    <span className="mt-1 inline-flex min-w-0 flex-wrap justify-center gap-x-1 wrap-anywhere">
                        {caption}
                    </span>
                </>
            ) : (
                caption
            )}
            <span className="min-w-0 text-xs leading-snug wrap-anywhere">
                {(!dial || unit !== "percent") && (
                    <span className="font-medium text-primary-100">{reading}</span>
                )}
                {note && (
                    <span className="text-primary-400 @max-[8.75rem]/metric:block">
                        {" "}
                        {note}
                    </span>
                )}
            </span>
            {!dial && (
                <span className={"resource-track " + colors[tone]} aria-hidden="true">
                    {amount !== null && <span style={{ width: amount + "%" }} />}
                </span>
            )}
        </span>
    );
}
