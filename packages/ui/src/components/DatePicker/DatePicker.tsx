import { CalendarDays, ChevronDown } from "lucide-react";
import { useRef } from "react";

import { cn } from "../../lib/classNames";
import { formatDateTimeParts } from "../../lib/formatDateTime";
import { FormField } from "../Form/FormField";
import { inputStyles } from "../Input/inputStyles";
import { usePopup } from "../Popover/usePopup";
import { MonthGrid } from "./MonthGrid";

/**
 * Choose a browser-local calendar date using the same date display as the dashboard.
 * @returns A labelled calendar popover with keyboard navigation and minimum-date support.
 */
export function DatePicker({
    label,
    hideLabel = false,
    value,
    onChange,
    minimumDate,
    disabled = false,
}: {
    readonly label: string;
    readonly hideLabel?: boolean;
    readonly value: Date;
    readonly onChange: (date: Date) => void;
    readonly minimumDate?: Date;
    readonly disabled?: boolean;
}) {
    const trigger = useRef<HTMLButtonElement>(null);
    const popup = usePopup(trigger, "bottom start", "form");
    const [displayDate] = formatDateTimeParts(value);
    return (
        <FormField
            label={label}
            className={cn(
                "@container/date-input min-w-0",
                hideLabel && "[&>label]:sr-only"
            )}
            disabled={disabled}
            controlId={popup.button.popoverTarget + "-button"}
        >
            <button
                type="button"
                id={popup.button.popoverTarget + "-button"}
                {...popup.button}
                disabled={disabled}
                aria-label={`Choose ${label}, selected ${displayDate}`}
                className={cn(
                    inputStyles,
                    "flex items-center gap-2 text-left tabular-nums @max-[11rem]/date-input:gap-1.5 @max-[11rem]/date-input:px-2"
                )}
            >
                <CalendarDays
                    size={16}
                    aria-hidden="true"
                    className="shrink-0 text-primary-400"
                />
                <span className="min-w-0 flex-1 truncate">{displayDate}</span>
                <ChevronDown
                    size={16}
                    aria-hidden="true"
                    className="shrink-0 text-primary-400 @max-[10.5rem]/date-input:hidden"
                />
            </button>
            <div
                {...popup.panel}
                className="z-70 max-h-[min(28rem,calc(100dvh-1rem))] w-80 max-w-[calc(100vw-1rem)] overflow-y-auto rounded-lg border border-primary-600 bg-primary-900 p-2 text-sm text-primary-100 shadow-xl shadow-black/40 outline-none"
            >
                {popup.open && (
                    <MonthGrid
                        selected={value}
                        minimumDate={minimumDate}
                        onSelect={(date) => {
                            const selected = new Date(date);
                            selected.setHours(12, 0, 0, 0);
                            onChange(selected);
                            popup.close();
                        }}
                    />
                )}
            </div>
        </FormField>
    );
}
