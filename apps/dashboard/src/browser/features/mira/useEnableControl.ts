import type { MiraSwitch } from "@homelab/contracts/mira";
import { formatDateTime } from "@homelab/ui";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";

/** Re-enable the exact switch version shown to the operator.
 * @returns The verified operation with its pending control and any error.
 */
export function useEnableControl() {
    return useOperation((control: MiraSwitch) =>
        api.mira.controls.setEnabled.mutate({
            key: control.key,
            version: control.version,
            enabled: true,
            reason: null,
            until: null,
        })
    );
}

/** Describe an operator pause without repeating the initial disabled state.
 * @param control - The most recent switch read from the server.
 * @returns A reason and/or a resume time, or no visible text.
 */
export function pauseDetails(control?: MiraSwitch) {
    if (!control || control.enabled) return;
    return [
        control.version > 1 && control.reason,
        control.until && `Resumes ${formatDateTime(control.until)}`,
    ]
        .filter(Boolean)
        .join(" · ");
}
