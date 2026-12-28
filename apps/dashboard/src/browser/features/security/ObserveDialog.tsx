import { ConfirmDialog, Notice } from "@homelab/ui";
import { useState } from "react";

import { ReasonField } from "./ReasonField";
import { useRequest } from "./useRequest";
import { useSecurityObserve } from "./useSecurityChange";

/** Return to Observe, where detections are recorded and nothing is refused.
 * @param props - The action that closes the dialog.
 * @returns A confirmation that finishes only when Traefik has confirmed the route is gone.
 */
export function ObserveDialog({ onClose }: { readonly onClose: () => void }) {
    const request = useRequest();
    const [reason, setReason] = useState("");
    const observe = useSecurityObserve();
    return (
        <ConfirmDialog
            title="Return to Observe?"
            description="Edge removes the block route and lifts every block. Detections continue. Sign-in, source limits and rate limits are unchanged."
            confirmLabel="Return to Observe"
            variant="primary"
            confirmDisabled={reason.trim().length === 0}
            onClose={onClose}
            onConfirm={async () => {
                await request.run(() =>
                    observe.mutateAsync({
                        requestId: request.requestId,
                        reason: reason.trim(),
                    })
                );
                onClose();
            }}
        >
            <ReasonField value={reason} onChange={setReason} />
            <Notice tone="neutral">
                Without the dashboard, run{" "}
                <code>sudo /usr/local/libexec/homelab-host edge-security off</code> on the
                Edge console.
            </Notice>
        </ConfirmDialog>
    );
}
