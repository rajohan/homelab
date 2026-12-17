import type { MiraSchedule } from "@homelab/contracts/mira";
import { Button, formatDateTime, Select } from "@homelab/ui";
import { FlaskConical } from "lucide-react";
import { useState } from "react";

import type { Sample } from "./AutomationPreview";
import { automationEvents, isInvestigation } from "./automationSchedule";
import { ObservationSample } from "./ObservationSample";

/** Supply a test event or exact occurrence without issuing an automation command.
 * @param props - Schedule and available instants, test handler and request state.
 * @returns Editable synthetic conditions and a non-submitting test action. */
export function AutomationSample({
    schedule,
    times,
    onTest,
    busy,
}: {
    readonly schedule: MiraSchedule;
    readonly times: readonly string[];
    readonly onTest: (sample: Sample | undefined) => void;
    readonly busy: boolean;
}) {
    const [event, setEvent] = useState<keyof typeof automationEvents>(
        schedule.kind === "event" ? schedule.event : "task_due"
    );
    const [value, setValue] = useState("0");
    const options = times.map((time, index) => ({
        value: String(index),
        label: formatDateTime(time),
    }));
    if (times[0])
        options.push({ value: "offset", label: "One second after the first time" });
    const selected = options.some((item) => item.value === value) ? value : "0";
    const instant =
        selected === "offset" && times[0]
            ? new Date(Date.parse(times[0]) + 1000).toISOString()
            : times[Number(selected)];
    if (
        schedule.kind === "event" &&
        isInvestigation(schedule.event) &&
        schedule.conditions
    )
        return (
            <ObservationSample
                event={schedule.event}
                rule={schedule.conditions}
                onTest={onTest}
                busy={busy}
            />
        );
    if (schedule.kind !== "event" && times.length === 0) return null;
    const execute = () => {
        if (schedule.kind === "event") onTest({ kind: "event", event });
        else if (instant) onTest({ kind: "clock", at: instant });
    };
    return (
        <div className="flex flex-wrap items-center gap-2">
            {schedule.kind === "event" ? (
                <Select
                    className="min-w-0 flex-[1_1_12rem]"
                    label="Sample event"
                    value={event}
                    options={Object.entries(automationEvents)
                        .filter(([key]) => !isInvestigation(key))
                        .map(([key, opt]) => ({
                            value: key as keyof typeof automationEvents,
                            label: opt.label,
                            icon: opt.icon,
                        }))}
                    onChange={(next) => {
                        setEvent(next);
                        onTest(undefined);
                    }}
                />
            ) : (
                <Select
                    label="Sample time"
                    className="min-w-0 flex-[1_1_12rem]"
                    options={options}
                    value={selected}
                    onChange={(next) => {
                        setValue(next);
                        onTest(undefined);
                    }}
                />
            )}
            <Button
                fullWidth
                className="min-w-0 flex-[1_1_6rem]"
                icon={FlaskConical}
                size="field"
                variant="secondary"
                busy={busy}
                onClick={execute}
            >
                Test
            </Button>
        </div>
    );
}
