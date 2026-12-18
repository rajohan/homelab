import { Check, ChevronDown, ListChecks, ListX, type LucideIcon } from "lucide-react";
import { type ReactNode, type RefObject, useRef, useState } from "react";

import { cn } from "../../lib/classNames";
import { Badge } from "../Badge/Badge";
import { Button } from "../Button/Button";
import { Checkbox } from "../Checkbox/Checkbox";
import { FormField } from "../Form/FormField";
import { inputStyles } from "../Input/inputStyles";
import { usePopup } from "../Popover/usePopup";
import { SearchInput } from "../SearchInput/SearchInput";

interface Option {
    readonly value: string;
    readonly label: string;
    readonly icon?: ReactNode;
    readonly detail?: string;
    /** Optional searchable alias, independent of private IDs. */
    readonly alias?: string;
}

/** Edit a set without closing the picker after each choice.
 * @param props - Named choices and their IDs. Optional bulk actions affect only visible matches.
 * @returns A labelled field and a searchable group of native checkboxes.
 */
export function MultiSelect({
    label,
    icon: Icon,
    options,
    value,
    onChange,
    disabled,
    placeholder,
    bulk = false,
    hideLabel = false,
    triggerRef,
    description,
}: {
    readonly label: string;
    readonly icon: LucideIcon;
    readonly options: readonly Option[];
    readonly value: readonly string[];
    readonly onChange: (values: string[]) => void;
    readonly disabled?: boolean;
    readonly placeholder: string;
    readonly bulk?: boolean;
    readonly hideLabel?: boolean;
    readonly triggerRef?: RefObject<HTMLButtonElement | null>;
    readonly description?: ReactNode;
}) {
    const local = useRef<HTMLButtonElement>(null);
    const [search, setSearch] = useState("");
    const searchable = options.length > 8 || search !== "";
    // Filter without changing sides or moving the search box under the pointer.
    const popup = usePopup(
        triggerRef ?? local,
        searchable ? "auto start" : "bottom start",
        "form"
    );
    const filter = search.trim().toLowerCase();
    const selected = new Set(value);
    const labels = new Map(options.map((o) => [o.value, o.label]));
    const names = value.flatMap((choice) => labels.get(choice) ?? []);
    const shown = options.filter(
        (o) =>
            !filter ||
            [o.label, o.alias, o.detail].some((part) =>
                part?.toLowerCase().includes(filter)
            )
    );
    const all = shown.length > 0 && shown.every((o) => selected.has(o.value));
    const uncheck = filter ? "Clear matches" : "Clear selection";
    const check = filter ? "Select matches" : "Select all";
    function change(ids: string[], checked: boolean) {
        const next = new Set(selected);
        for (const id of ids) {
            if (checked) next.add(id);
            else next.delete(id);
        }
        onChange([...next]);
    }
    const id = popup.panel.id;
    return (
        <>
            <FormField
                label={label}
                className={hideLabel ? "[&>label]:sr-only" : ""}
                controlId={id + "-trigger"}
                description={description}
            >
                <button
                    {...popup.button}
                    type="button"
                    id={id + "-trigger"}
                    aria-describedby={
                        description
                            ? id + "-value " + id + "-trigger-hint"
                            : id + "-value"
                    }
                    disabled={disabled}
                    className={cn(
                        inputStyles,
                        "flex items-center gap-2 text-left data-open:border-accent-400"
                    )}
                >
                    <Icon
                        size={16}
                        className="shrink-0 text-accent-300"
                        aria-hidden="true"
                    />
                    <span
                        className="min-w-0 flex-1 truncate"
                        id={id + "-value"}
                        title={names.join(", ") || undefined}
                    >
                        {names.join(", ") || placeholder}
                    </span>
                    {names.length > 1 && <Badge tone="info">{names.length}</Badge>}
                    <ChevronDown
                        size={15}
                        aria-hidden="true"
                        className="shrink-0 text-primary-400"
                    />
                </button>
            </FormField>
            <div
                {...popup.panel}
                onToggle={(event) => {
                    popup.panel.onToggle();
                    if (event.newState === "closed") setSearch("");
                }}
                className={cn(
                    "z-70 w-(--button-width) max-w-[calc(100vw-1rem)] min-w-[min(16rem,calc(100vw-1rem))] overflow-y-auto overscroll-contain rounded-lg border border-primary-600 bg-surface-field text-sm text-primary-100 shadow-xl shadow-black/35 outline-none [--popup-limit:24rem]",
                    searchable && "data-[side=top]:h-96"
                )}
            >
                {popup.open && (
                    <fieldset
                        aria-label={label}
                        disabled={disabled}
                        className={cn(
                            "min-w-0",
                            searchable &&
                                "grid h-full max-h-[calc(min(var(--popup-room),var(--popup-limit))-2px)] grid-rows-[auto_minmax(4rem,1fr)]"
                        )}
                    >
                        <div className="space-y-1.5 border-b border-primary-700 bg-surface-heading p-1.5">
                            {searchable && (
                                <SearchInput
                                    label={`Search ${label.toLowerCase()}`}
                                    placeholder="Search"
                                    value={search}
                                    onChange={setSearch}
                                    onKeyDown={(event) => {
                                        if (event.key === "Enter") event.preventDefault();
                                        if (
                                            event.key === "Escape" &&
                                            search &&
                                            !event.nativeEvent.isComposing
                                        ) {
                                            event.preventDefault();
                                            setSearch("");
                                        }
                                    }}
                                />
                            )}
                            <div className="flex items-center justify-between gap-1">
                                {bulk ? (
                                    <Button
                                        variant="ghost"
                                        size="sm"
                                        className="px-2"
                                        icon={all ? ListX : ListChecks}
                                        disabled={shown.length === 0}
                                        onClick={() =>
                                            change(
                                                shown.map((o) => o.value),
                                                !all
                                            )
                                        }
                                    >
                                        {all ? uncheck : check}
                                    </Button>
                                ) : (
                                    <span className="px-2 text-xs text-primary-300">
                                        {value.length} selected
                                    </span>
                                )}
                                <Button
                                    variant="ghost"
                                    size="sm"
                                    className="px-2 text-accent-300"
                                    icon={Check}
                                    onClick={popup.close}
                                >
                                    Done
                                </Button>
                            </div>
                        </div>
                        <div className={cn("p-1", searchable && "overflow-y-auto")}>
                            {shown.length === 0 && (
                                <p className="p-3 text-primary-400">No matches</p>
                            )}
                            {shown.map((item) => (
                                <Checkbox
                                    key={item.value}
                                    label={item.label}
                                    checked={selected.has(item.value)}
                                    onChange={(checked) => change([item.value], checked)}
                                >
                                    {item.icon}
                                    <span className="min-w-0 wrap-anywhere">
                                        {item.label}
                                        {item.detail && (
                                            <span className="block text-xs leading-5 text-primary-300">
                                                {item.detail}
                                            </span>
                                        )}
                                    </span>
                                </Checkbox>
                            ))}
                        </div>
                    </fieldset>
                )}
            </div>
        </>
    );
}
