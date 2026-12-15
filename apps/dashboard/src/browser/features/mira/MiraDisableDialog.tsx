import type { MiraSwitch } from "@homelab/contracts/mira";
import {
    DateTimePicker,
    dateTimePickerDefault,
    dateTimePickerTimestamp,
    FieldsForm,
    Modal,
    Switch,
} from "@homelab/ui";
import { Pause } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";

function pauseDescription(key: string) {
    if (key === "computer:browser")
        return "Stops the browser and prevents new sessions until Browser is enabled again.";
    if (key.startsWith("skill:"))
        return "Pauses new loads of this guidance. Previously loaded guidance remains in conversations. Integration access is managed separately.";
    if (key === "integration:agentmail")
        return "Pauses mailbox access and skips queued automatic email runs. Running work has a separate Stop control.";
    if (key === "code:main")
        return "Pauses new code execution on Main. Cleanup continues while paused.";
    if (key.startsWith("integration:"))
        return "Pauses access to this integration. Other integrations keep their own settings.";
    if (key === "autonomy")
        return "Skips queued automatic runs and requests a stop for running calendar reminders. Use Stop for other running work. Manual runs remain available.";
    return "Skips queued automatic runs for this schedule. Use Stop for running work. Run now remains available.";
}

/**
 * Capture intentional pause state without converting it into a health warning.
 * @returns A shared disable dialog with a reason and optional automatic resume.
 */
export function MiraDisableDialog({
    control,
    title,
    onClose,
}: {
    readonly control: MiraSwitch;
    readonly title: string;
    readonly onClose: () => void;
}) {
    const [timed, setTimed] = useState(control.until !== null);
    const [openedAt] = useState(Date.now);
    const [until, setUntil] = useState(() =>
        dateTimePickerDefault(control.until, openedAt + 3_600_000)
    );
    const timestamp = dateTimePickerTimestamp(until);
    const invalid = !Number.isFinite(timestamp) || timestamp <= openedAt;
    const change = useOperation((reason: string) =>
        api.mira.controls.setEnabled.mutate({
            key: control.key,
            version: control.version,
            enabled: false,
            reason,
            until: timed ? new Date(timestamp).toISOString() : null,
        })
    );
    return (
        <Modal
            icon={Pause}
            title={`Pause ${title}`}
            description={pauseDescription(control.key)}
            onClose={onClose}
            dismissible={!change.isPending}
        >
            <FieldsForm
                fields={[
                    {
                        name: "reason",
                        label: "Reason",
                        initial: control.reason ?? "",
                        maximum: 1000,
                    },
                ]}
                submitLabel="Pause"
                onCancel={onClose}
                isSubmitDisabled={() => timed && invalid}
                onSubmit={async (values) => {
                    await change.mutateAsync(values.reason ?? "");
                    onClose();
                }}
            >
                <div className="space-y-4">
                    <Switch
                        label="Resume automatically"
                        checked={timed}
                        disabled={change.isPending}
                        onChange={setTimed}
                        description="Otherwise this remains paused until you enable it."
                    />
                    {timed && (
                        <DateTimePicker
                            label="Resume at"
                            value={until}
                            onChange={setUntil}
                            minimumDate={new Date(openedAt)}
                            disabled={change.isPending}
                            error={
                                invalid
                                    ? "Choose a valid future date and time."
                                    : undefined
                            }
                        />
                    )}
                </div>
            </FieldsForm>
        </Modal>
    );
}
