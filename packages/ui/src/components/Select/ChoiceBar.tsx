import { cn } from "../../lib/classNames";

/**
 * Offer a short set of mutually exclusive filters without opening a menu. The choices meet
 * edge to edge, so only the outer corners of the bar are rounded.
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
    readonly options: readonly { value: T; label: string; count?: number | string }[];
    readonly onChange: (value: T) => void;
}) {
    return (
        <fieldset
            aria-label={label}
            className={cn(
                "max-w-full items-center rounded-lg border border-primary-700 bg-primary-950 p-0.5",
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
                        "inline-flex items-center justify-center gap-1.5 px-2.5 text-sm font-medium first:rounded-l-md last:rounded-r-md",
                        size === "field"
                            ? "min-h-[calc(var(--spacing-form-control)-var(--spacing)-2px)]"
                            : "min-h-11 pointer-fine:min-h-8",
                        fullWidth &&
                            item.count !== undefined &&
                            "flex-wrap content-center gap-y-0 self-stretch",
                        item.value === value
                            ? "bg-accent-900 text-accent-100 ring-1 ring-accent-400/40 ring-inset"
                            : "text-primary-400 hover:bg-primary-800 hover:text-primary-50"
                    )}
                >
                    {item.label}
                    {item.count !== undefined && (
                        <span className="text-xs tabular-nums opacity-80">
                            {item.count}
                        </span>
                    )}
                </button>
            ))}
        </fieldset>
    );
}
