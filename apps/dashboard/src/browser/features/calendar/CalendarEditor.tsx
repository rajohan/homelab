import { calendarFields } from "@homelab/contracts/generated/tools";
import {
    calendarEndTimestamp,
    type CalendarEvent,
    type CalendarInput,
} from "@homelab/contracts/miraCalendar";
import {
    Button,
    ChoiceBar,
    ConfirmDialog,
    DatePicker,
    DateTimePicker,
    dateTimePickerTimestamp,
    dateTimePickerValue,
    ErrorNotice,
    Fieldset,
    FormField,
    Input,
    Inspector,
    Notice,
    RecordActions,
    Switch,
    Textarea,
} from "@homelab/ui";
import { CalendarDays, CircleX, ClockArrowDown, Save, Wrench } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { floatingDay } from "./calendarDays";
import { calendarEditorDraft } from "./calendarEditorDraft";
import { reminderInstant, reminderSelection } from "./calendarReminder";
import { CalendarReminderField } from "./CalendarReminderField";
import { MaintenanceFields, type MaintenanceScope } from "./MaintenanceFields";

const viewerTimeZone = Intl.DateTimeFormat().resolvedOptions().timeZone;

/** Create, edit or remove an appointment using the shared dashboard controls.
 * @param props - Selected day, optional existing revision, and close action.
 * @returns An event editor with explicit deletion and interval validation.
 */
export function CalendarEditor({
    day,
    event: initialEvent,
    maintenance = false,
    onClose,
}: {
    day: Date;
    event?: CalendarEvent | undefined;
    maintenance?: boolean;
    onClose: () => void;
}) {
    // Keep the revision the operator opened while background calendar reads refresh.
    const [draft] = useState(() => calendarEditorDraft(day, initialEvent));
    const target = draft.target;
    const [original] = useState(initialEvent);
    const [windowMode, setWindowMode] = useState(maintenance || !!original?.maintenance);
    const [scope, setScope] = useState<MaintenanceScope>(
        original?.maintenance ?? { host: "" }
    );
    const [checkedAt, setCheckedAt] = useState(Date.now);
    const [title, setTitle] = useState(draft.title);
    const [location, setLocation] = useState(draft.location);
    const [notes, setNotes] = useState(draft.notes);
    const [floating, setAllDay] = useState(draft.allDay);
    const allDay = !windowMode && floating;
    const [start, setStart] = useState(draft.start);
    const [chosenEnd, setEnd] = useState(target ? draft.end : undefined);
    const [confirmDelete, setConfirmDelete] = useState(false);
    const from = allDay ? floatingDay(start.date) : dateTimePickerTimestamp(start);
    // New events follow their start until the operator chooses an end.
    // Existing end instants keep their original precision and DST offset.
    const suggestedEnd = Number.isFinite(from)
        ? dateTimePickerValue(from + 3_600_000)
        : draft.end;
    const end = chosenEnd ?? (allDay ? { ...draft.end, date: start.date } : suggestedEnd);
    const until = allDay
        ? floatingDay(end.date) + 86_400_000
        : dateTimePickerTimestamp(end);
    function boundary(value: number) {
        if (!allDay || !Number.isFinite(value)) return value;
        return calendarEndTimestamp({
            allDay,
            endsAt: new Date(value).toISOString(),
            timeZone: draft.timeZone,
        });
    }
    const localStart = boundary(from);
    const localEnd = boundary(until);
    const [operator, setOperator] = useState(() =>
        reminderSelection(draft.operatorReminderAt, localStart, draft.timeZone)
    );
    const [mira, setMira] = useState(() =>
        reminderSelection(draft.miraReminderAt, localStart, draft.timeZone)
    );
    const operatorAt = reminderInstant(operator, localStart, draft.timeZone);
    const miraAt = reminderInstant(mira, localStart, draft.timeZone);
    function reminderError(
        at: number | null,
        recipient: "operator" | "mira",
        now = checkedAt
    ) {
        if (at === null) return null;
        if (!Number.isFinite(at)) return "Choose a valid reminder time.";
        if (allDay && recipient === "mira" && at >= localEnd)
            return "Choose a time before this all-day event ends.";
        if (at > localEnd) return "Choose a time on or before the event ends.";
        const saved =
            recipient === "mira" ? draft.miraReminderAt : draft.operatorReminderAt;
        if (at < now && !(saved && Date.parse(saved) === at))
            return "Choose a reminder time in the future.";
        return null;
    }
    const operatorError = reminderError(operatorAt, "operator");
    const miraError = reminderError(miraAt, "mira");
    const validInterval = Number.isFinite(from) && Number.isFinite(until) && until > from;
    const originalScope = original?.maintenance;
    const sameWindow =
        original &&
        from === Date.parse(original.startsAt) &&
        originalScope?.host === scope.host &&
        originalScope.service === scope.service &&
        originalScope.deferRule === scope.deferRule;
    let invalidWindow;
    if (windowMode && validInterval) {
        if (until - from > 43_200_000)
            invalidWindow = "Choose a window of 12 hours or less.";
        else if (scope.deferRule && from < checkedAt && !sameWindow)
            invalidWindow = "Choose a future start to defer investigations.";
    }
    const valid =
        validInterval &&
        !operatorError &&
        !miraError &&
        !invalidWindow &&
        (!windowMode || !!scope.host);
    const save = useOperation(
        (input: CalendarInput, signal) =>
            target
                ? api.mira.calendar.update.mutate({ ...input, ...target }, { signal })
                : api.mira.calendar.create.mutate(input, { signal }),
        onClose
    );
    const remove = useOperation((saved: NonNullable<typeof target>, signal) =>
        api.mira.calendar.delete.mutate(saved, { signal })
    );
    const pending = save.isPending || remove.isPending;
    const appointmentTitle = target ? "Edit event" : "New event";
    const windowTitle = target ? "Edit maintenance" : "Plan maintenance";
    const editorTitle = windowMode ? windowTitle : appointmentTitle;
    return (
        <Inspector
            editor
            returnTo={maintenance ? "maintenance windows" : "calendar"}
            title={editorTitle}
            icon={windowMode ? Wrench : CalendarDays}
            description={
                viewerTimeZone === draft.timeZone
                    ? `Times shown in ${viewerTimeZone}.`
                    : `Times shown in ${viewerTimeZone}. Event time zone: ${draft.timeZone}.`
            }
            onClose={onClose}
            dismissible={!pending}
        >
            <form
                className="flex flex-col gap-4"
                onSubmit={(e) => {
                    e.preventDefault();
                    const now = Date.now();
                    if (
                        reminderError(operatorAt, "operator", now) ||
                        reminderError(miraAt, "mira", now)
                    ) {
                        setCheckedAt(now);
                        return;
                    }
                    if (valid && title.trim())
                        save.mutate({
                            title,
                            location,
                            notes,
                            allDay,
                            ...(windowMode && { maintenance: scope }),
                            timeZone: draft.timeZone,
                            startsAt: new Date(from).toISOString(),
                            endsAt: new Date(until).toISOString(),
                            operatorReminderAt:
                                operatorAt === null
                                    ? null
                                    : new Date(operatorAt).toISOString(),
                            miraReminderAt:
                                miraAt === null ? null : new Date(miraAt).toISOString(),
                        });
                }}
            >
                {!target && !maintenance && (
                    <ChoiceBar<"event" | "window">
                        label="Event type"
                        fullWidth
                        value={windowMode ? "window" : "event"}
                        onChange={(kind) => setWindowMode(kind === "window")}
                        options={[
                            { value: "event", label: "Event" },
                            { value: "window", label: "Maintenance" },
                        ]}
                    />
                )}
                <div
                    className={
                        windowMode
                            ? "grid gap-3"
                            : "grid items-end gap-3 @min-[34rem]/inspector:grid-cols-[minmax(0,1fr)_auto]"
                    }
                >
                    <FormField label={windowMode ? "Maintenance title" : "Event title"}>
                        <Input
                            required
                            maxLength={calendarFields.title.maxLength}
                            value={title}
                            onChange={(e) => setTitle(e.target.value)}
                        />
                    </FormField>
                    {!windowMode && (
                        <div className="flex min-h-10 items-center">
                            <Switch
                                label="All day"
                                checked={allDay}
                                onChange={setAllDay}
                            />
                        </div>
                    )}
                </div>
                {allDay ? (
                    <div className="grid gap-4 @min-[34rem]/inspector:grid-cols-2">
                        <DatePicker
                            label="First day"
                            value={start.date}
                            onChange={(date) => setStart({ ...start, date })}
                        />
                        <DatePicker
                            label="Last day"
                            minimumDate={start.date}
                            value={end.date}
                            onChange={(date) => setEnd({ ...end, date })}
                        />
                    </div>
                ) : (
                    <div className="grid gap-4 @min-[39rem]/inspector:grid-cols-2">
                        <DateTimePicker
                            label="Starts"
                            value={start}
                            onChange={setStart}
                        />
                        <DateTimePicker
                            label="Ends"
                            minimumDate={start.date}
                            value={end}
                            onChange={setEnd}
                        />
                    </div>
                )}
                {!validInterval && (
                    <Notice tone="danger" urgent>
                        Choose an end after the start.
                    </Notice>
                )}
                {invalidWindow && (
                    <Notice tone="danger" urgent>
                        {invalidWindow}
                    </Notice>
                )}
                {windowMode &&
                    original &&
                    Date.parse(original.startsAt) < checkedAt &&
                    checkedAt < Date.parse(original.endsAt) &&
                    until > checkedAt && (
                        <Button
                            variant="secondary"
                            size="sm"
                            className="self-end"
                            icon={ClockArrowDown}
                            onClick={() => {
                                const now = Date.now();
                                setCheckedAt(now);
                                setEnd(dateTimePickerValue(Math.min(now, until)));
                            }}
                        >
                            Set end to now
                        </Button>
                    )}
                {windowMode && <MaintenanceFields value={scope} onChange={setScope} />}
                <Fieldset legend="Reminders">
                    <div className="grid gap-3 @min-[34rem]/inspector:grid-cols-2">
                        <CalendarReminderField
                            label="Notify me"
                            description="Sends a dashboard notification."
                            selection={operator}
                            onChange={setOperator}
                            error={operatorError ?? undefined}
                        />
                        <CalendarReminderField
                            label="Wake Mira"
                            description="Starts a chat when automatic work is enabled."
                            selection={mira}
                            onChange={setMira}
                            error={miraError ?? undefined}
                        />
                    </div>
                </Fieldset>
                <FormField label="Location">
                    <Input
                        maxLength={calendarFields.location.maxLength}
                        value={location}
                        onChange={(e) => setLocation(e.target.value)}
                    />
                </FormField>
                <FormField label="Notes">
                    <Textarea
                        maxLength={calendarFields.notes.maxLength}
                        value={notes}
                        onChange={(e) => setNotes(e.target.value)}
                    />
                </FormField>
                {save.error && <ErrorNotice error={save.error} />}
                <RecordActions
                    deleteLabel={windowMode ? "Delete window" : "Delete event"}
                    onDelete={target ? () => setConfirmDelete(true) : undefined}
                    deleteDisabled={pending}
                >
                    <Button
                        icon={CircleX}
                        variant="secondary"
                        disabled={pending}
                        onClick={onClose}
                    >
                        Cancel
                    </Button>
                    <Button
                        icon={Save}
                        type="submit"
                        busy={save.isPending}
                        disabled={!valid || !title.trim()}
                    >
                        {windowMode ? "Save window" : "Save event"}
                    </Button>
                </RecordActions>
            </form>
            {confirmDelete && target && (
                <ConfirmDialog
                    title={windowMode ? "Delete window?" : "Delete event?"}
                    description={
                        windowMode
                            ? `Remove “${draft.title}” from the calendar and end any deferral for this window?`
                            : `Remove “${draft.title}” from the shared calendar?`
                    }
                    confirmLabel={windowMode ? "Delete window" : "Delete event"}
                    onClose={() => setConfirmDelete(false)}
                    onConfirm={async () => {
                        await remove.mutateAsync(target);
                        onClose();
                    }}
                />
            )}
        </Inspector>
    );
}
