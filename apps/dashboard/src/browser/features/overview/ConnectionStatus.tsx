import { Button, buttonStyles, Notice, SectionPanel } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import { CloudOff, RotateCw, Settings } from "lucide-react";

/** Offer recovery when all operational reads have failed without hiding independent agent requests.
 * @param props - Refresh progress and a retry for the affected queries.
 * @returns A failure notice with access to account settings.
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
            <Notice tone="danger">
                {disconnected
                    ? "Could not refresh system health, requests or activity. Any visible items may be out of date."
                    : "Dashboard readings are unavailable. Infrastructure health is unknown."}
            </Notice>
            <div className="flex flex-wrap gap-2">
                <Button
                    icon={RotateCw}
                    busy={busy}
                    busyLabel="Checking…"
                    onClick={onRetry}
                >
                    Try again
                </Button>
                <Link to="/settings" className={buttonStyles({ variant: "secondary" })}>
                    <Settings size={16} aria-hidden="true" />
                    Open settings
                </Link>
            </div>
        </SectionPanel>
    );
}
