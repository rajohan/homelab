import { DatePicker } from "../DatePicker/DatePicker";
import { Fieldset } from "../Form/Fieldset";
import { TimePicker } from "../TimePicker/TimePicker";
import type { DateTimePickerValue } from "./dateTimeValue";

/**
 * Compose the shared calendar and 24-hour time selectors as one validated group.
 * @returns A responsive date/time field without native browser picker controls.
 */
export function DateTimePicker({
    label,
    hideLabel = false,
    value,
    onChange,
    minimumDate,
    error,
    disabled = false,
}: {
    readonly label: string;
    /** Keep the group name accessible when the preceding control already labels it. */
    readonly hideLabel?: boolean;
    readonly value: DateTimePickerValue;
    readonly onChange: (value: DateTimePickerValue) => void;
    readonly minimumDate?: Date;
    readonly error?: string | undefined;
    readonly disabled?: boolean;
}) {
    return (
        <Fieldset
            legend={label}
            hideLegend={hideLabel}
            className="@container/date-time"
            disabled={disabled}
            {...(error === undefined ? {} : { error })}
        >
            <div className="grid min-w-0 grid-cols-1 items-start gap-2 @min-[18.75rem]/date-time:grid-cols-2">
                <DatePicker
                    label={label + " · Date (DD.MM.YYYY)"}
                    hideLabel
                    value={value.date}
                    {...(minimumDate === undefined ? {} : { minimumDate })}
                    disabled={disabled}
                    onChange={(date) => onChange({ ...value, date })}
                />
                <TimePicker
                    label={label + " · Time (24-hour)"}
                    hideLabel
                    value={value.time}
                    disabled={disabled}
                    onChange={(time) => onChange({ ...value, time })}
                />
            </div>
        </Fieldset>
    );
}
