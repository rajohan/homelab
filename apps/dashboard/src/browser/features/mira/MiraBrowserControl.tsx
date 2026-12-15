import type { MiraSwitch } from "@homelab/contracts/mira";
import { Badge, ErrorNotice, LoadingState, SectionPanel } from "@homelab/ui";
import { Globe } from "lucide-react";

import { BrowserProfileControls } from "./BrowserProfileControls";
import { MiraControlButton } from "./MiraControlButton";
import { pauseDetails, useEnableControl } from "./useEnableControl";

/**
 * Expose the existing account-level browser pause without granting access to a site.
 * @param props - Current account switches read by the Automations page.
 * @returns Account pause and saved-data controls; Mira starts task sessions directly.
 */
export function MiraBrowserControl({
    controls,
    loading,
}: {
    readonly loading: boolean;
    readonly controls: readonly MiraSwitch[] | undefined;
}) {
    const enable = useEnableControl();
    const control = controls?.find((entry) => entry.key === "computer:browser");

    const pause = pauseDetails(control);
    return (
        <SectionPanel
            title="Server browser"
            icon={Globe}
            description="Sessions close when a task ends. Saved sign-ins stay in these profiles, separate from your browser."
            badge={
                control && (
                    <Badge tone={control.enabled ? "positive" : "neutral"}>
                        {control.enabled ? "Enabled" : "Paused"}
                    </Badge>
                )
            }
            actions={
                control && (
                    <MiraControlButton
                        title="Browser"
                        control={control}
                        enable={enable}
                    />
                )
            }
        >
            {loading && <LoadingState label="Loading browser control…" />}
            {enable.error && <ErrorNotice error={enable.error} />}
            {pause && <p className="text-sm text-primary-400">{pause}</p>}
            <BrowserProfileControls />
        </SectionPanel>
    );
}
