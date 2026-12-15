import { Notice, RetryNotice, SectionPanel } from "@homelab/ui";
import { CloudOff } from "lucide-react";

/** Offer recovery when all operational reads have failed without hiding independent agent requests.
 * @param props - Refresh progress and a retry for the affected queries.
 * @returns A failure notice with one retry action for the unavailable readings.
 */
export function ConnectionStatus({
    busy,
    disconnected,
    onRetry,
}: {
    readonly busy: boolean;
    readonly disconnected: boolean;
    readonly onRetry: () => void;
}) {
    return (
        <SectionPanel
            title={disconnected ? "Overview unavailable" : "Operations"}
            icon={CloudOff}
        >
            <RetryNotice busy={busy} onRetry={onRetry}>
                <Notice tone="danger">
                    {disconnected
                        ? "Could not refresh system health, requests or activity. Any visible items may be out of date."
                        : "Dashboard readings are unavailable. Infrastructure health is unknown."}
                </Notice>
            </RetryNotice>
        </SectionPanel>
    );
}
