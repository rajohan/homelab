import type { MiraSwitch } from "@homelab/contracts/mira";

import { api } from "../../api/client";
import { PauseForm } from "../operations/PauseForm";

function pauseDescription(key: string) {
    if (key === "computer:browser")
        return "Stops the browser and prevents new sessions until Browser is enabled again.";
    if (key.startsWith("skill:"))
        return "Pauses new loads of this guidance. Previously loaded guidance remains in conversations. Integration access is managed separately.";
    if (key === "integration:agentmail") return "";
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
    return (
        <PauseForm
            title={`Pause ${title}`}
            description={pauseDescription(control.key)}
            submitLabel="Pause"
            reason={control.reason}
            until={control.until}
            onClose={onClose}
            onPause={({ reason, until }, signal) =>
                api.mira.controls.setEnabled.mutate(
                    {
                        key: control.key,
                        version: control.version,
                        enabled: false,
                        reason,
                        until: until === null ? null : new Date(until).toISOString(),
                    },
                    { signal }
                )
            }
        />
    );
}
