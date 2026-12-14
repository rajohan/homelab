import { Listbox, ListboxButton, ListboxOption, ListboxOptions } from "@headlessui/react";
import { Check, ChevronDown, ChevronsUpDown, type LucideIcon } from "lucide-react";
import {
    type ReactNode,
    type RefObject,
    useContext,
    useEffect,
    useReducer,
    useRef,
} from "react";

import { cn } from "../../lib/classNames";
import {
    FormFieldInvalidContext,
    FormFieldLabelContext,
} from "../../lib/formFieldContext";
import { buttonStyles } from "../Button/buttonStyles";
import { inputStyles } from "../Input/inputStyles";

export interface SelectOption<T extends string> {
    readonly value: T;
    readonly label: ReactNode;
    /** What the closed select shows while this option is chosen. The label by default. */
    readonly selected?: ReactNode;
    readonly disabled?: boolean;
}

/**
 * Select one value with shared styling and Headless UI keyboard navigation.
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
    readonly compact?: boolean;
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
    const [generation, dismiss] = useReducer((value: number) => value + 1, 0);
    useEffect(() => {
        if (!closeOnWindowBlur) return;
        const leave = () => {
            // A sibling native document receives no DOM pointer event in this window.
            if (trigger.current?.getAttribute("aria-expanded") === "true") dismiss();
        };
        window.addEventListener("blur", leave);
        return () => window.removeEventListener("blur", leave);
    }, [closeOnWindowBlur, trigger]);
    return (
        <Listbox
            key={generation}
            value={value}
            onChange={(next) => {
                const button = trigger.current;
                onChange(next);
                if (!button || !returnFocusRef) return;
                const doc = button.ownerDocument;
                doc.defaultView?.requestAnimationFrame(() => {
                    if (!button.isConnected && doc.activeElement === doc.body)
                        returnFocusRef.current?.focus();
                });
            }}
            invalid={invalid}
            {...(disabled === undefined ? {} : { disabled })}
        >
            <ListboxButton
                ref={trigger}
                onKeyDown={(event) => {
                    // Enter on a closed picker should open it even inside an editor form.
                    if (
                        event.key === "Enter" &&
                        !event.nativeEvent.isComposing &&
                        event.currentTarget.getAttribute("aria-expanded") === "false"
                    ) {
                        event.preventDefault();
                        if (!event.repeat) event.currentTarget.click();
                    }
                }}
                aria-label={labelled ? undefined : label}
                title={compact ? label : undefined}
                className={cn(
                    compact
                        ? buttonStyles({
                              variant: "secondary",
                              size: "sm",
                              className:
                                  "min-w-0 max-w-full border border-primary-600 px-2.5 text-xs data-open:border-accent-400",
                          })
                        : inputStyles,
                    "group flex items-center justify-between gap-3 text-left",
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
                    className={cn(
                        "min-w-0 flex-1",
                        labelled && !compact
                            ? "wrap-anywhere whitespace-normal"
                            : "truncate"
                    )}
                >
                    {chosen?.selected ?? chosen?.label}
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
            </ListboxButton>
            <ListboxOptions
                anchor={{
                    to: compact ? "bottom end" : "bottom start",
                    gap: 4,
                    padding: 8,
                }}
                modal={false}
                className={cn(
                    compact ? "w-max min-w-44" : "w-(--button-width)",
                    "z-70 max-h-72 max-w-[calc(100vw-1rem)] overflow-y-auto overscroll-contain rounded-lg border border-primary-600 bg-primary-900 p-1 text-sm shadow-xl shadow-black/35 outline-none"
                )}
            >
                {options.map((option) => (
                    <ListboxOption
                        key={option.value}
                        value={option.value}
                        disabled={option.disabled ?? false}
                        className="group flex min-h-11 cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-primary-200 select-none data-disabled:cursor-not-allowed data-disabled:opacity-50 data-focus:bg-primary-700 data-focus:text-primary-50 data-selected:bg-accent-950 data-selected:font-semibold data-selected:text-accent-200 sm:min-h-9"
                    >
                        <Check
                            size={14}
                            aria-hidden="true"
                            className="invisible shrink-0 text-accent-300 group-data-selected:visible"
                        />
                        <span className="min-w-0 wrap-anywhere whitespace-normal">
                            {option.label}
                        </span>
                    </ListboxOption>
                ))}
            </ListboxOptions>
        </Listbox>
    );
}
