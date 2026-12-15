import type { LucideIcon } from "lucide-react";

import { cn } from "../../lib/classNames";

/**
 * Offer a short set of mutually exclusive filters without opening a menu.
 * @returns Labelled buttons with the selected choice exposed to assistive technology.
 */
export function ChoiceBar<T extends string>({
    label,
    value,
    options,
    onChange,
    fullWidth = false,
    size = "compact",
}: {
    readonly label: string;
    readonly fullWidth?: boolean;
    readonly size?: "compact" | "field";
    readonly value: T;
    readonly options: readonly {
        value: T;
        label: string;
        icon?: LucideIcon;
        /** How many items the choice shows, as quiet text beside its label. */
        count?: number | string;
        /** How many items wait under the choice, such as unread ones, in an accent pill. */
        badge?: number | string;
    }[];
    readonly onChange: (value: T) => void;
}) {
    return (
        <fieldset
            aria-label={label}
            className={cn(
                "max-w-full min-w-0 items-center gap-0.5 rounded-lg border border-primary-700 bg-surface-panel p-0.5",
                size === "field" && "min-h-form-control items-stretch",
                fullWidth
                    ? "grid w-full auto-cols-fr grid-flow-col"
                    : "inline-flex flex-wrap"
            )}
        >
            {options.map((item) => (
                <button
                    key={item.value}
                    type="button"
                    aria-pressed={item.value === value}
                    onClick={() => onChange(item.value)}
                    className={cn(
                        "inline-flex items-center justify-center gap-1.5 rounded-md px-2.5 text-sm font-medium transition-colors motion-reduce:transition-none",
                        size === "field"
                            ? "min-h-[calc(var(--spacing-form-control)-var(--spacing)-2px)]"
                            : "min-h-11 pointer-fine:min-h-8",
                        fullWidth &&
                            item.count !== undefined &&
                            "flex-wrap content-center gap-y-0 self-stretch",
                        item.value === value
                            ? "bg-accent-400/15 text-accent-300 ring-1 ring-accent-400/20 ring-inset"
                            : "text-primary-400 hover:bg-primary-700 hover:text-primary-50"
                    )}
                >
                    {item.icon && <item.icon size={16} aria-hidden="true" />}
                    {item.label}
                    {item.count !== undefined && (
                        <span className="text-xs tabular-nums opacity-80">
                            {item.count}
                        </span>
                    )}
                    {item.badge !== undefined && (
                        <span className="inline-flex h-4.5 min-w-4.5 shrink-0 items-center justify-center rounded-full bg-accent-500 px-1.25 text-[0.625rem] leading-none font-semibold text-white tabular-nums">
                            {item.badge}
                        </span>
                    )}
                </button>
            ))}
        </fieldset>
    );
}
