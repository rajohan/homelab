import type {
    ScheduleConfiguration,
    ScheduleSummary,
} from "@homelab/contracts/operations";
import { FormField, Input, Select, TimePicker } from "@homelab/ui";
import { useState } from "react";

import { api } from "../../api/client";
import { RecordEditor } from "../operations/RecordEditor";
import { useOperation } from "../operations/useOperation";
import { scheduleField } from "./scheduleForm";

const descriptions = {
    cron: "Five fields: minute, hour, day of month, month, day of week. For example, 0 4 * * * runs every day at 04:00.",
    daily: "Runs once a day at the selected time, following the system clock.",
    interval: "Missed intervals are combined into one run rather than replayed.",
} as const;

/**
 * Edit interval, daily or five-field cron schedules using the single system clock.
 * @returns A validated cadence editor with no per-job time zone setting.
 */
export function ScheduleEditor({
    schedule,
    onClose,
}: {
    readonly schedule: ScheduleSummary;
    readonly onClose: () => void;
}) {
    const [kind, setKind] = useState(schedule.schedule.kind);
    const [drafts, setDrafts] = useState<Partial<Record<typeof kind, string>>>({});
    const field = scheduleField(schedule.schedule, kind, drafts[kind]);
    const edit = (value: string) => setDrafts({ ...drafts, [kind]: value });
    const update = useOperation((configuration: ScheduleConfiguration, signal) =>
        api.schedules.update.mutate(
            { id: schedule.id, version: schedule.version, schedule: configuration },
            { signal }
        )
    );
    return (
        <RecordEditor
            kind="schedule"
            editing
            description={schedule.label}
            dirty={field.changed}
            invalid={!!field.error}
            pending={update.isPending}
            error={update.error}
            onClose={onClose}
            onSave={() => update.mutateAsync(field.configuration)}
        >
            <FormField label="Schedule type">
                <Select
                    value={kind}
                    onChange={setKind}
                    disabled={update.isPending}
                    options={[
                        { value: "daily", label: "Daily" },
                        { value: "interval", label: "Interval" },
                        { value: "cron", label: "Cron" },
                    ]}
                />
            </FormField>
            {kind === "daily" ? (
                <TimePicker
                    label={field.label}
                    value={field.value}
                    onChange={edit}
                    disabled={update.isPending}
                    error={field.error}
                />
            ) : (
                <FormField label={field.label} error={field.error}>
                    <Input
                        required
                        value={field.value}
                        placeholder={kind === "cron" ? "0 4 * * *" : undefined}
                        maxLength={field.maximum}
                        onChange={(event) => edit(event.target.value)}
                    />
                </FormField>
            )}
            <p className="text-xs text-primary-400">{descriptions[kind]}</p>
        </RecordEditor>
    );
}
