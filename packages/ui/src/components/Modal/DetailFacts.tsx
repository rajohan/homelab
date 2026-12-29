import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import { cn } from "../../lib/classNames";

const layouts = {
    grid: {
        list: "grid grid-cols-[repeat(auto-fit,minmax(min(100%,8rem),1fr))] gap-x-5 gap-y-3",
        field: "min-w-0",
    },
    list: {
        list: "grid gap-x-4 gap-y-2 @min-[17rem]/facts:grid-cols-[fit-content(40%)_minmax(0,1fr)]",
        field: "col-span-full grid min-w-0 grid-cols-subgrid items-baseline",
    },
    row: {
        list: "grid gap-x-4 gap-y-2 @min-[14rem]/facts:grid-cols-[auto_minmax(0,1fr)] @min-[37rem]/facts:grid-flow-col @min-[37rem]/facts:grid-cols-none",
        field: "col-span-full grid min-w-0 grid-cols-subgrid items-baseline @min-[37rem]/facts:col-span-1 @min-[37rem]/facts:block",
    },
    inline: {
        list: "flex flex-wrap items-baseline gap-x-4 gap-y-1",
        field: "flex min-w-0 flex-wrap items-baseline gap-x-1.5",
    },
    properties: {
        list: "grid gap-3 @min-[14rem]/properties:grid-cols-[max-content_minmax(0,1fr)] @min-[34rem]/properties:grid-cols-[repeat(auto-fit,minmax(10rem,1fr))]",
        field: "col-span-full grid min-w-0 grid-cols-subgrid items-center gap-y-1.5 rounded-lg border border-primary-700 bg-surface-card p-3 @min-[34rem]/properties:col-span-1 @min-[34rem]/properties:flex @min-[34rem]/properties:flex-col @min-[34rem]/properties:items-start",
    },
};

/** Display named readings in a compact definition list that flows with the available width.
 * @returns Values and their optional measurement context.
 */
export function DetailFacts({
    items,
    layout = "grid",
}: {
    /** Use list to keep one fact per line, or row for a short set that fits side by side. */
    readonly layout?: keyof typeof layouts;
    readonly items: readonly {
        label: string;
        value: ReactNode;
        detail?: string;
        icon?: LucideIcon;
    }[];
}) {
    const properties = layout === "properties";
    const pairs = layout === "grid" && items.length === 4;
    const list = (
        <dl
            className={cn(
                layouts[layout].list,
                pairs &&
                    "grid-cols-1 @min-[17.25rem]/facts:grid-cols-2 @min-[35.75rem]/facts:grid-cols-4"
            )}
        >
            {items.map(({ label, value, detail, icon: Icon }) => (
                <div key={label} className={layouts[layout].field}>
                    <dt
                        className={cn(
                            "text-xs font-medium text-primary-400",
                            Icon && "flex items-center gap-2"
                        )}
                    >
                        {Icon && (
                            <Icon aria-hidden="true" size={15} className="shrink-0" />
                        )}
                        {label}
                    </dt>
                    <dd
                        className={cn(
                            "text-sm font-medium wrap-anywhere text-primary-100 tabular-nums",

                            properties
                                ? "flex min-w-0 items-center @min-[34rem]/properties:text-base @min-[34rem]/properties:font-semibold"
                                : "mt-0.5"
                        )}
                    >
                        {value}
                    </dd>
                    {detail && (
                        <dd
                            className={cn(
                                "mt-0.5 text-xs leading-relaxed text-primary-400",
                                layout === "row" && "@min-[14rem]/facts:col-start-2",
                                layout === "list" && "@min-[17rem]/facts:col-start-2"
                            )}
                        >
                            {detail}
                        </dd>
                    )}
                </div>
            ))}
        </dl>
    );
    if (layout === "list" || layout === "row" || pairs)
        return <div className="@container/facts">{list}</div>;
    return properties ? <div className="@container/properties">{list}</div> : list;
}
