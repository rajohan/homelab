import type { MiraSwitch } from "@homelab/contracts/mira";

import { api } from "../../api/client";
import { PauseForm } from "../operations/PauseForm";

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
