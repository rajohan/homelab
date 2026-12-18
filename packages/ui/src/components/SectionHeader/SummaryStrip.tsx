import type { ComponentProps, CSSProperties, ReactNode } from "react";

import { MetricStat } from "./MetricStat";

const inset = "px-0.5 @min-[18rem]/summary:px-2 @min-[30rem]/summary:px-3";

/** Group related counts on one surface, keeping each label with its reading as space changes.
 * @param props - A group name, its readings and an optional action aligned with the readings.
 * @returns A definition list with balanced columns on narrow and wide screens.
 */
export function SummaryStrip({
    items,
    label,
    children,
}: {
    readonly children?: ReactNode;
    readonly label?: string;
    readonly items: readonly Pick<
        ComponentProps<typeof MetricStat>,
        "label" | "value" | "detail" | "attention" | "tone" | "toggle"
    >[];
}) {
    if (items.length === 0) return null;
    const columns = Math.min(items.length, 6);
    const compactColumns = columns > 3 ? 2 : columns;
    return (
        <div className="@container/summary min-w-0">
            <dl
                aria-label={label}
                style={
                    {
                        "--compact-columns": compactColumns,
                        "--wide-columns": columns,
                    } as CSSProperties
                }
                className="grid grid-cols-[repeat(var(--compact-columns),minmax(0,1fr))] gap-1 rounded-lg bg-primary-800/65 p-1.5 @min-[48rem]/summary:grid-cols-[repeat(var(--wide-columns),minmax(0,1fr))]"
            >
                {items.map((item) => (
                    <MetricStat
                        key={item.label}
                        {...item}
                        appearance="summary"
                        className={inset}
                    />
                ))}
            </dl>
            {children && <div className={"mx-1.5 mt-1 " + inset}>{children}</div>}
        </div>
    );
}
