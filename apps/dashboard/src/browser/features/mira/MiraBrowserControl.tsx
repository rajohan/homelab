import type { MiraSwitch } from "@homelab/contracts/mira";
import { Badge, ErrorNotice, LoadingState, Notice } from "@homelab/ui";
import { Globe } from "lucide-react";

import { InventoryToolbar } from "../operations/InventoryToolbar";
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
        <>
            <InventoryToolbar
                title="Server browser"
                icon={Globe}
                badge={
                    control && (
                        <Badge tone={control.enabled ? "positive" : "neutral"}>
                            {control.enabled ? "Enabled" : "Paused"}
                        </Badge>
                    )
                }
                primary={
                    control && (
                        <MiraControlButton
                            title="Browser"
                            control={control}
                            enable={enable}
                        />
                    )
                }
            >
                <p className="text-sm text-primary-400 @min-[24rem]/inventory-tools:ps-8">
                    Task sessions close automatically. Saved sign-ins stay on the server,
                    separate from your browser.
                </p>
                {loading && <LoadingState label="Loading browser control…" />}
                {enable.error && <ErrorNotice error={enable.error} />}
                {pause && <Notice tone="neutral">{pause}</Notice>}
            </InventoryToolbar>
            <BrowserProfileControls />
        </>
    );
}
