import type { ScheduleSummary } from "@homelab/contracts/operations";

import { api } from "../../api/client";
import { PauseForm } from "../operations/PauseForm";

/** Bind both pause actions to the selected schedule version.
 * @param props - Schedule as reviewed, any new conflict and the close action.
 * @returns A disable confirmation or an editor for an existing pause.
 */
export function DisableScheduleDialog({
    schedule,
    changed,
    onClose,
}: {
    readonly schedule: ScheduleSummary;
    readonly changed: boolean;
    readonly onClose: () => void;
}) {
    return (
        <PauseForm
            editing={!schedule.enabled}
            title={schedule.enabled ? "Disable schedule" : "Edit disable reason"}
            description={
                schedule.enabled
                    ? `Future runs of “${schedule.label}” will pause. Running and queued jobs will continue.`
                    : schedule.label
            }
            submitLabel={schedule.enabled ? "Disable" : "Save changes"}
            reason={schedule.disableReason}
            until={schedule.disabledUntil}
            warning={
                changed ? "The schedule changed. Reopen it before saving." : undefined
            }
            onClose={onClose}
            onPause={(input, signal) =>
                api.schedules.setEnabled.mutate(
                    {
                        ...input,
                        id: schedule.id,
                        version: schedule.version,
                        enabled: false,
                    },
                    { signal }
                )
            }
        />
    );
}
