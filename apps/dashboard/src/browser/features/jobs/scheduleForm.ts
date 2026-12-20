import { checkScheduleConfiguration } from "@homelab/contracts/generated/httpValidators";
import { cronExpressionMaxLength } from "@homelab/contracts/generated/tools";
import type { ScheduleConfiguration } from "@homelab/contracts/operations";

/**
 * Keep an existing schedule in whole units for the lifetime of its editor.
 * @param seconds - Stored interval in seconds.
 * @returns Label and number of seconds in one input unit.
 */
export function intervalUnit(seconds: number) {
    return seconds % 60 === 0
        ? { label: "Interval in minutes", scale: 60 }
        : { label: "Interval in seconds", scale: 1 };
}

/**
 * Keep the editable text separate from the validated server value. In
 * particular, an interval in seconds must not be rounded to whole minutes.
 * @param current - The revision opened by the operator.
 * @param kind - The selected schedule type.
 * @param draft - Text entered for this type, including an unfinished value.
 * @returns The active control, its error and the configuration to save.
 */
export function scheduleField(
    current: ScheduleConfiguration,
    kind: ScheduleConfiguration["kind"],
    draft?: string
) {
    const seconds = current.kind === "interval" ? current.intervalSeconds : 3600;
    const unit = intervalUnit(seconds);
    const defaults = {
        daily: current.kind === "daily" ? current.time : "04:00",
        cron: current.kind === "cron" ? current.expression : "0 4 * * *",
        interval: String(seconds / unit.scale),
    };
    const value = draft ?? defaults[kind];
    const changed = current.kind !== kind || value !== defaults[kind];
    function field(
        label: string,
        maximum: number,
        configuration: ScheduleConfiguration,
        message: string
    ) {
        let error;
        if (!value.trim()) error = label + " is required.";
        else if (value.length > maximum || !checkScheduleConfiguration(configuration))
            error = message;
        return { value, label, maximum, configuration, changed, error };
    }
    if (kind === "daily")
        return field(
            "Time",
            5,
            { kind, time: value },
            "Enter a time from 00:00 to 23:59."
        );
    if (kind === "cron")
        return field(
            "Cron expression",
            cronExpressionMaxLength,
            { kind, expression: value.trim() },
            "Enter a cron expression with five fields."
        );
    return field(
        unit.label,
        unit.scale === 1 ? 7 : 12,
        { kind, intervalSeconds: Number(value) * unit.scale },
        unit.scale === 1
            ? "Enter a whole number from 60 to 2592000 seconds."
            : "Enter an interval from 1 to 43200 minutes, in whole seconds."
    );
}
