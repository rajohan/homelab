import { Check, ChevronDown, ChevronsUpDown, type LucideIcon } from "lucide-react";
import { type ReactNode, type RefObject, useContext, useRef } from "react";

import { cn } from "../../lib/classNames";
import {
    FormFieldInvalidContext,
    FormFieldLabelContext,
} from "../../lib/formFieldContext";
import { buttonStyles } from "../Button/buttonStyles";
import { inputStyles } from "../Input/inputStyles";
import { usePopup } from "../Popover/usePopup";

export interface SelectOption<T extends string> {
    readonly value: T;
    readonly label: ReactNode;
    /** What the closed select shows while this option is chosen. The label by default. */
    readonly selected?: ReactNode;
    readonly disabled?: boolean;
}

/**
 * Select one value with shared styling and native keyboard navigation.
 * @returns A controlled listbox with a bounded, anchored option panel.
 */
export function Select<T extends string>({
    label,
    options,
    value,
    onChange,
    disabled,
    icon: Icon,
    compact = false,
    disclosure = false,
    closeOnWindowBlur = false,
    triggerRef,
    returnFocusRef,
    className,
}: {
    readonly className?: string;
    readonly icon?: LucideIcon;
    /** Use the toolbar width and typography while keeping the shared field height. */
    readonly compact?: boolean;
    /** A leading toolbar selector opens from its start edge and turns its chevron. */
    readonly disclosure?: boolean;
    readonly closeOnWindowBlur?: boolean;
    readonly triggerRef?: RefObject<HTMLButtonElement | null>;
    /** Receive focus if the selection removes this picker from the form. */
    readonly returnFocusRef?: RefObject<HTMLElement | null>;
    readonly label?: string;
    readonly options: readonly SelectOption<T>[];
    readonly value: T;
    readonly onChange: (value: T) => void;
    readonly disabled?: boolean;
}) {
    const invalid = useContext(FormFieldInvalidContext);
    const labelled = useContext(FormFieldLabelContext);
    const chosen = options.find((option) => option.value === value);
    const local = useRef<HTMLButtonElement>(null);
    const trigger = triggerRef ?? local;
    const popup = usePopup(
        trigger,
        compact && !disclosure ? "bottom end" : "bottom start",
        "listbox",
        closeOnWindowBlur
    );
    // A field name overrides the button text. Keep the current value available
    // alongside any hint or error, unless the name already includes it.
    const selected = chosen?.selected ?? chosen?.label;
    const selectedId = popup.panel.id + "-value";
    const describeValue =
        labelled ||
        (label && (typeof selected !== "string" || !label.endsWith(selected)));
    const describedBy = [chosen && describeValue && selectedId, labelled?.describedBy]
        .filter(Boolean)
        .join(" ");
    function choose(next: T) {
        popup.close();
        const button = trigger.current;
        onChange(next);
        if (!button || !returnFocusRef) return;
        const doc = button.ownerDocument;
        doc.defaultView?.requestAnimationFrame(() => {
            if (!button.isConnected && doc.activeElement === doc.body)
                returnFocusRef.current?.focus();
        });
    }
    return (
        <>
            <button
                type="button"
                {...popup.button}
                id={labelled?.id}
                aria-describedby={describedBy || undefined}
                data-invalid={invalid || undefined}
                disabled={disabled ?? labelled?.disabled}
                aria-haspopup="listbox"
                aria-label={labelled ? undefined : label}
                title={compact ? label : undefined}
                className={cn(
                    compact
                        ? buttonStyles({
                              variant: "secondary",
                              size: "field",
                              className:
                                  "min-w-0 max-w-full border border-primary-600 px-2.5 text-xs data-open:border-accent-400",
                          })
                        : inputStyles,
                    "group flex items-center justify-between gap-3 text-left",
                    labelled && !compact && "max-[20rem]:gap-1 max-[20rem]:px-2",
                    className
                )}
            >
                {Icon && (
                    <Icon
                        aria-hidden="true"
                        size={15}
                        className="shrink-0 text-accent-300"
                    />
                )}
                <span
                    id={selectedId}
                    className={cn(
                        "min-w-0 flex-1",
                        labelled &&
                            !compact &&
                            (chosen?.disabled
                                ? "text-sm max-[20rem]:tracking-tight"
                                : "max-[20rem]:text-sm"),
                        labelled && !compact
                            ? "wrap-anywhere whitespace-normal"
                            : "truncate"
                    )}
                >
                    {selected}
                </span>
                {Icon || disclosure ? (
                    <ChevronDown
                        size={14}
                        aria-hidden="true"
                        className={cn(
                            "shrink-0 text-primary-400",
                            disclosure && "group-aria-expanded:rotate-180"
                        )}
                    />
                ) : (
                    <ChevronsUpDown
                        size={16}
                        aria-hidden="true"
                        className="shrink-0 text-primary-400"
                    />
                )}
            </button>
            <div
                {...popup.panel}
                // eslint-disable-next-line jsx-a11y/prefer-tag-over-role -- Options include rich labels and a distinct compact selection.
                role="listbox"
                aria-invalid={invalid}
                aria-label={label ?? "Options"}
                className={cn(
                    compact ? "w-max min-w-44" : "w-(--button-width) min-w-28",
                    "z-70 max-w-[calc(100vw-1rem)] overflow-y-auto overscroll-contain rounded-lg border border-primary-600 bg-surface-field p-1 text-sm shadow-xl shadow-black/35 outline-none"
                )}
            >
                {popup.open &&
                    options.map((option) => (
                        <button
                            type="button"
                            // eslint-disable-next-line jsx-a11y/prefer-tag-over-role -- A native option cannot hold the checkmark and full multiline label here.
                            role="option"
                            key={option.value}
                            tabIndex={-1}
                            onClick={() => choose(option.value)}
                            aria-selected={option.value === value}
                            data-selected={option.value === value || undefined}
                            disabled={option.disabled}
                            aria-disabled={option.disabled}
                            className="group flex min-h-11 w-full cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-left text-primary-200 select-none hover:bg-white/8 hover:text-primary-50 focus:outline-none focus-visible:bg-white/10 focus-visible:text-primary-50 focus-visible:ring-2 focus-visible:ring-accent-300 focus-visible:ring-inset disabled:cursor-not-allowed disabled:opacity-50 data-selected:bg-accent-950 data-selected:font-semibold data-selected:text-accent-200 sm:min-h-9"
                        >
                            <Check
                                size={14}
                                aria-hidden="true"
                                className="invisible shrink-0 text-accent-300 group-data-selected:visible"
                            />
                            <span className="min-w-0 wrap-anywhere whitespace-normal">
                                {option.label}
                            </span>
                        </button>
                    ))}
            </div>
        </>
    );
}
