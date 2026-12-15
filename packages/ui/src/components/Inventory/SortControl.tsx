import type { TableSort } from "@homelab/contracts/tableSort";
import { ArrowDown, ArrowUp, ArrowUpDown } from "lucide-react";

import { IconButton } from "../Button/IconButton";
import { Select } from "../Select/Select";

/** Pick a sort field and direction for the list named by the caller.
 * @returns A keyboard-accessible field picker and a direction button.
 */
export function SortControl({
    label,
    options,
    sort,
    onChange,
    onReset,
}: {
    readonly label: string;
    readonly options: readonly { label: string; value: string }[];
    readonly sort: TableSort | null;
    readonly onReset?: () => void;
    readonly onChange: (sort: TableSort) => void;
}) {
    const ascending = sort?.direction === "ascending";
    const next = ascending ? "descending" : "ascending";
    const name = options.find((option) => option.value === sort?.id)?.label;
    return (
        <div
            className={`@container/sort-picker flex-1 ${sort ? "min-w-23" : "min-w-11"}`}
        >
            <fieldset
                data-sorted={sort?.direction}
                aria-label={`Order ${label}`}
                className="flex w-full min-w-0 items-center justify-end gap-1"
            >
                <Select
                    label={name ? `Sort ${label} by ${name}` : `Sort ${label}`}
                    className={
                        sort
                            ? "min-w-0 gap-1 px-1.5 @max-[11.5rem]/sort-picker:select-icon-only"
                            : "min-w-0 gap-2 px-2 @max-[6.5rem]/sort-picker:select-icon-only"
                    }
                    compact
                    icon={ArrowUpDown}
                    options={
                        onReset
                            ? [
                                  {
                                      value: "",
                                      label: "Default order",
                                      selected: "Sort by",
                                  },
                                  ...options,
                              ]
                            : options
                    }
                    value={sort?.id ?? ""}
                    onChange={(id) => {
                        if (onReset && !id) onReset();
                        else onChange({ direction: sort?.direction ?? "ascending", id });
                    }}
                />
                {sort && (
                    <IconButton
                        variant="secondary"
                        icon={ascending ? ArrowUp : ArrowDown}
                        size="sm"
                        label={`Sorted ${sort.direction}. Sort ${label} ${next}`}
                        onClick={() => onChange({ ...sort, direction: next })}
                        className="border border-primary-600 sm:size-9"
                    />
                )}
            </fieldset>
        </div>
    );
}
