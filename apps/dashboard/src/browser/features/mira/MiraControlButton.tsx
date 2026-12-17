import type { MiraSwitch } from "@homelab/contracts/mira";
import { Button } from "@homelab/ui";
import { Pause, Play } from "lucide-react";
import { useState } from "react";

import { MiraDisableDialog } from "./MiraDisableDialog";
import type { useEnableControl } from "./useEnableControl";

/** Keep the action beside its name and preserve the displayed version during confirmation.
 * @returns A labelled control and, on request, an optional timed pause.
 */
export function MiraControlButton({
    control,
    title,
    enable,
    disabled,
}: {
    readonly control: MiraSwitch;
    readonly title: string;
    readonly enable: ReturnType<typeof useEnableControl>;
    readonly disabled?: boolean;
}) {
    const [paused, setPaused] = useState<MiraSwitch>();
    const action = control.enabled ? "Pause" : "Enable";
    const label = `${action} ${title}`;
    return (
        <>
            <Button
                icon={control.enabled ? Pause : Play}
                variant="secondary"
                size="sm"
                className="@max-[20rem]/inventory-tools:size-11 @max-[20rem]/inventory-tools:px-0 @max-[19rem]/page-header:size-11 @max-[19rem]/page-header:px-0 @max-[15rem]/catalog-row:size-11 @max-[15rem]/catalog-row:px-0"
                aria-label={label}
                title={label}
                busy={enable.isPending && enable.variables?.key === control.key}
                disabled={disabled || enable.isPending}
                onClick={() =>
                    control.enabled ? setPaused(control) : enable.mutate(control)
                }
            >
                <span className="@max-[20rem]/inventory-tools:hidden @max-[19rem]/page-header:hidden @max-[15rem]/catalog-row:hidden">
                    {action}
                </span>
            </Button>
            {paused && (
                <MiraDisableDialog
                    control={paused}
                    title={title}
                    onClose={() => setPaused(undefined)}
                />
            )}
        </>
    );
}
