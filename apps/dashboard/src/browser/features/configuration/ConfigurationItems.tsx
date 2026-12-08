import { Button } from "@homelab/ui";
import type { ReactNode } from "react";

/**
 * List the files, units or accounts behind one configuration status.
 * @param props - Heading, entries and the actions offered for each entry.
 * @returns A named list, or nothing when there are no entries.
 */
export function ConfigurationItems({
    title,
    note,
    items,
    actions = [],
    disabled,
}: {
    readonly title: string;
    readonly note?: ReactNode;
    readonly items: readonly string[];
    readonly actions?: readonly {
        readonly label: string;
        readonly available?: (item: string) => boolean;
        readonly onSelect: (item: string) => void;
    }[];
    readonly disabled: boolean;
}) {
    if (items.length === 0) return null;
    return (
        <div className="min-w-0 space-y-1.5">
            <h4 className="text-sm font-semibold">{title}</h4>
            {note && <p className="text-sm text-primary-400">{note}</p>}
            <ul className="divide-y divide-primary-700/60">
                {items.map((item) => (
                    <li
                        key={item}
                        className="flex flex-wrap items-center justify-between gap-2 py-1.5"
                    >
                        <code className="min-w-0 text-xs wrap-anywhere text-primary-200">
                            {item}
                        </code>
                        <span className="flex flex-wrap gap-2">
                            {actions
                                .filter((action) => action.available?.(item) ?? true)
                                .map((action) => (
                                    <Button
                                        key={action.label}
                                        size="sm"
                                        variant="secondary"
                                        disabled={disabled}
                                        aria-label={`${action.label}: ${item}`}
                                        onClick={() => action.onSelect(item)}
                                    >
                                        {action.label}
                                    </Button>
                                ))}
                        </span>
                    </li>
                ))}
            </ul>
        </div>
    );
}
