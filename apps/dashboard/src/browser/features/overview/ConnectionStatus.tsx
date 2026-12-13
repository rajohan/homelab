import { Button, buttonStyles, Notice, SectionPanel } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import { CloudOff, RotateCw, Settings } from "lucide-react";

/** Offer recovery when all operational reads have failed without hiding independent agent requests.
 * @param props - Refresh progress and a retry for the affected queries.
 * @returns A failure notice with access to account settings.
 */
export function ConnectionStatus({
    busy,
    onRetry,
}: {
    readonly busy: boolean;
    readonly onRetry: () => void;
}) {
    return (
        <SectionPanel title="Operations" icon={CloudOff}>
            <Notice tone="danger">
                Dashboard readings are unavailable. Infrastructure health is unknown.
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
