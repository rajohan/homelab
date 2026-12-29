import { ConfirmDialog, Notice } from "@homelab/ui";
import { useState } from "react";

import { ReasonField } from "./ReasonField";
import { useRequest } from "./useRequest";
import { useSecurityObserve } from "./useSecurityChange";

/** Return to Observe, where detections are recorded and nothing is refused, or stay there when blocking is about to come back by itself.
 * @param props - Whether Edge is in Observe and waits to bring confirmed blocking back, and the action that closes the dialog.
 * @returns A confirmation that finishes only when Traefik has confirmed the route is gone.
 */
export function ObserveDialog({
    pending,
    onClose,
}: {
    readonly pending: boolean;
    readonly onClose: () => void;
}) {
    const request = useRequest();
    const [reason, setReason] = useState("");
    const observe = useSecurityObserve();
    return (
        <ConfirmDialog
            title={pending ? "Stay in Observe?" : "Return to Observe?"}
            description={
                pending
                    ? "Edge withdraws the confirmed terms and drops the blocks it kept for them, so blocking does not come back by itself. Detections continue. Sign-in, source limits and rate limits are unchanged."
                    : "Edge removes the block route and lifts every block. Detections continue. Sign-in, source limits and rate limits are unchanged."
            }
            confirmLabel={pending ? "Stay in Observe" : "Return to Observe"}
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
