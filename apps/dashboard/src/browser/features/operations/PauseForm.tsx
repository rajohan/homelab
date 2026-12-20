import {
    DateTimePicker,
    dateTimePickerDefault,
    dateTimePickerTimestamp,
    Form,
    FormField,
    Input,
    Modal,
    Notice,
    Switch,
} from "@homelab/ui";
import { Pause } from "lucide-react";
import { useId, useRef, useState } from "react";

import { EditorActions } from "./EditorActions";
import { RecordEditor } from "./RecordEditor";
import { useExpired } from "./useExpired";
import { useOperation } from "./useOperation";

type PauseRequest = { reason: string; until: number | null };

/** Collect an intentional pause without changing the target's time or revision on refresh.
 * @param props - Reviewed target, original values and its versioned pause operation.
 * @returns A short confirmation for a new pause or an inspector to edit an existing pause.
 */
export function PauseForm({
    title,
    description = "",
    submitLabel,
    editing = false,
    reason: previousReason,
    until: previousUntil,
    warning,
    onPause,
    onClose,
}: {
    readonly title: string;
    readonly description?: string;
    readonly submitLabel: string;
    readonly editing?: boolean;
    readonly reason: string | null;
    readonly until: string | number | null;
    readonly warning?: string | undefined;
    readonly onPause: (input: PauseRequest, signal: AbortSignal) => Promise<unknown>;
    readonly onClose: () => void;
}) {
    const form = useId();
    const submitting = useRef(false);
    const [openedAt] = useState(Date.now);
    const [edit, setEdit] = useState<string>();
    const reason = edit ?? previousReason ?? "";
    const [timed, setTimed] = useState(previousUntil !== null);
    const [until, setUntil] = useState(() =>
        dateTimePickerDefault(previousUntil, openedAt + 3_600_000)
    );
    const timestamp = timed ? dateTimePickerTimestamp(until) : null;
    const expired = useExpired(timestamp ?? 0);
    const invalidTime = timed && expired;
    const invalid = !!warning || invalidTime || !reason.trim() || reason.length > 1000;
    const save = useOperation((input: PauseRequest, signal) => {
        // Step-up can finish after the chosen time, even on a retry.
        if (input.until !== null && !(input.until > Date.now()))
            throw new Error("The resume time has passed. Choose a later time.");
        return onPause(input, signal);
    });
    const submit = () => save.mutateAsync({ reason, until: timestamp });
    const fields = (
        <>
            <FormField
                label="Reason"
                error={
                    edit !== undefined && !reason.trim()
                        ? "Reason is required."
                        : undefined
                }
            >
                <Input
                    name="reason"
                    required
                    maxLength={1000}
                    placeholder="Planned maintenance"
                    value={reason}
                    onChange={(event) => setEdit(event.target.value)}
                />
            </FormField>
            <Switch
                className="items-center"
                label="Resume automatically"
                checked={timed}
                onChange={setTimed}
            />
            {timed && (
                <DateTimePicker
                    label="Resume at"
                    value={until}
                    onChange={setUntil}
                    minimumDate={new Date(openedAt)}
                    disabled={save.isPending}
                    error={
                        invalidTime ? "Choose a valid future date and time." : undefined
                    }
                />
            )}
            {warning && !save.isPending && <Notice tone="warning">{warning}</Notice>}
        </>
    );
    if (editing)
        return (
            <RecordEditor
                kind="pause"
                editing
                title={title}
                description={description}
                submitLabel={submitLabel}
                dirty={
                    reason !== (previousReason ?? "") ||
                    timestamp !==
                        (previousUntil === null
                            ? null
                            : new Date(previousUntil).getTime())
                }
                pending={save.isPending}
                invalid={invalid}
                error={save.error}
                onSave={submit}
                onClose={onClose}
            >
                {fields}
            </RecordEditor>
        );
    return (
        <Modal
            icon={Pause}
            title={title}
            description={description}
            onClose={onClose}
            dismissible={!save.isPending}
            footer={
                <EditorActions
                    label={submitLabel}
                    icon={Pause}
                    form={form}
                    pending={save.isPending}
                    disabled={invalid}
                    error={save.error}
                    onClose={onClose}
                />
            }
        >
            <Form
                id={form}
                className="flex min-w-0 flex-col gap-4"
                inert={save.isPending}
                onSubmit={async () => {
                    if (invalid || submitting.current) return;
                    submitting.current = true;
                    try {
                        await submit();
                        onClose();
                    } catch {
                        submitting.current = false;
                    }
                }}
            >
                {fields}
            </Form>
        </Modal>
    );
}
