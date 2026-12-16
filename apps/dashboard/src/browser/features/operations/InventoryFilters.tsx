import type { LucideIcon } from "lucide-react";

const tones = {
    normal: "text-primary-300",
    positive: "text-emerald-300",
    warning: "text-amber-300",
    danger: "text-red-300",
    info: "text-accent-300",
};

/**
 * Narrow a directory by selecting a count while keeping its overall totals visible.
 * @param props - Named group of related filters, counts before filtering and the current choice.
 * @returns A single pressed button per active filter, including the unfiltered view.
 */
export function InventoryFilters<T extends string>({
    label,
    items,
    compact = false,
    value,
    onChange,
}: {
    readonly label: string;
    /** Four short filter names may share one line even on a phone. */
    readonly compact?: boolean;
    readonly items: readonly {
        readonly id: T;
        readonly label: string;
        readonly count: number | null;
        readonly icon: LucideIcon;
        readonly tone?: keyof typeof tones;
        readonly hint?: string;
    }[];
    readonly value: T;
    readonly onChange: (filter: T) => void;
}) {
    return (
        <fieldset aria-label={label} className="@container/counts">
            <div
                data-compact={compact || undefined}
                className="grid grid-cols-2 gap-1.5 @min-[14.5rem]/counts:@max-[35rem]/counts:data-compact:grid-cols-4 @min-[35rem]/counts:auto-cols-fr @min-[35rem]/counts:grid-flow-col @min-[35rem]/counts:grid-cols-none @min-[35rem]/counts:gap-2 @max-[26rem]/counts:data-compact:[&_button]:flex @max-[26rem]/counts:data-compact:[&_button]:flex-col @max-[26rem]/counts:data-compact:[&_button]:justify-center @max-[26rem]/counts:data-compact:[&_button]:px-1 @max-[26rem]/counts:data-compact:[&_svg]:hidden"
            >
                {items.map(({ id, label: name, count, icon: Icon, tone, hint }) => (
                    <button
                        type="button"
                        key={id}
                        aria-pressed={value === id}
                        onClick={() => onChange(id)}
                        title={hint}
                        className="group relative grid min-h-12 min-w-0 cursor-pointer grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-x-2 overflow-hidden rounded-xl border border-primary-700 bg-surface-card px-3 py-2 text-left text-sm transition-colors hover:bg-primary-700 focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-accent-300 aria-pressed:border-accent-400/70 aria-pressed:bg-accent-500/10 motion-reduce:transition-none @max-[41rem]/counts:grid-cols-[auto_minmax(0,1fr)] @max-[21rem]/counts:gap-x-1.5 @max-[21rem]/counts:px-2 @max-[16rem]/counts:gap-x-0 @min-[49rem]/counts:min-h-16 @min-[49rem]/counts:px-4 @max-[16rem]/counts:[&>span]:col-span-full @max-[16rem]/counts:[&>span]:col-start-1 @max-[16rem]/counts:[&>svg]:hidden"
                    >
                        <Icon
                            size={17}
                            aria-hidden="true"
                            className={
                                tone && count
                                    ? tones[tone]
                                    : "text-primary-400 group-aria-pressed:text-accent-300"
                            }
                        />
                        <span className="min-w-0 text-xs leading-snug wrap-anywhere text-primary-300 group-aria-pressed:text-primary-50 @min-[46rem]/counts:text-sm">
                            {name}
                        </span>
                        <span className="min-w-0 text-lg leading-tight font-semibold tracking-tight wrap-anywhere text-primary-50 tabular-nums @max-[41rem]/counts:col-start-2 @min-[49rem]/counts:text-xl">
                            {count ?? "—"}
                        </span>
                    </button>
                ))}
            </div>
        </fieldset>
    );
}
