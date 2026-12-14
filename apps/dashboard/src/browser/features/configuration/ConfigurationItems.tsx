import { Button } from "@homelab/ui";
import type { LucideIcon } from "lucide-react";

/**
 * List the files, units or accounts behind one configuration status.
 * @param props - Heading, entries and the actions offered for each entry.
 * @returns A named list, or nothing when there are no entries.
 */
export function ConfigurationItems({
    title,
    icon: Icon,
    quiet = false,
    note,
    items,
    actions = [],
    disabled,
}: {
    readonly title: string;
    readonly icon: LucideIcon;
    readonly quiet?: boolean;
    readonly note: string;
    readonly items: readonly string[];
    readonly actions?: readonly {
        readonly label: string;
        readonly icon: LucideIcon;
        readonly available?: (item: string) => boolean;
        readonly onSelect: (item: string) => void;
    }[];
    readonly disabled: boolean;
}) {
    if (items.length === 0) return null;
    return (
        <div className="min-w-0 py-3 first:pt-0 last:pb-0">
            <h4 className="flex items-center gap-2 text-sm font-semibold">
                <Icon
                    size={16}
                    aria-hidden="true"
                    className={
                        quiet ? "shrink-0 text-primary-400" : "shrink-0 text-amber-300"
                    }
                />
                {title}
                <span className="text-xs font-normal text-primary-400 tabular-nums">
                    {items.length}
                </span>
            </h4>
            <p className="mt-0.5 ps-6 text-xs leading-relaxed text-primary-400">{note}</p>
            <ul className="mt-1 @min-[18rem]/configuration:ps-6">
                {items.map((item) => {
                    const offered = actions.filter(
                        (action) => action.available?.(item) ?? true
                    );
                    return (
                        <li
                            key={item}
                            className="grid min-w-0 grid-cols-[minmax(0,1fr)] items-center gap-x-4 gap-y-2 border-t border-primary-700/60 py-2 first:border-t-0 @min-[40rem]/configuration:grid-cols-[minmax(0,1fr)_auto]"
                        >
                            <code className="min-w-0 font-mono text-xs leading-5 wrap-anywhere text-primary-100">
                                {item}
                            </code>
                            {offered.length > 0 && (
                                <div className="flex flex-wrap gap-2 *:flex-1 @min-[40rem]/configuration:justify-end @min-[40rem]/configuration:*:flex-none">
                                    {offered.map((action) => (
                                        <Button
                                            key={action.label}
                                            icon={action.icon}
                                            size="sm"
                                            variant="secondary"
                                            disabled={disabled}
                                            aria-label={`${action.label}: ${item}`}
                                            onClick={() => action.onSelect(item)}
                                        >
                                            {action.label}
                                        </Button>
                                    ))}
                                </div>
                            )}
                        </li>
                    );
                })}
            </ul>
        </div>
    );
}
