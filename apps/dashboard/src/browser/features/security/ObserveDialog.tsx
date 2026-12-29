import { ConfirmDialog, Notice } from "@homelab/ui";

import { EdgeCommand } from "./EdgeCommand";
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
    const choice = pending ? "Stay in Observe" : "Return to Observe";
    const observe = useSecurityObserve();
    return (
        <ConfirmDialog
            title={choice + "?"}
            description={
                pending
                    ? "Discard saved blocks and prevent automatic resumption. Detection continues."
                    : "Lift local and list-based blocks. Detection and sign-in limits stay active."
            }
            confirmLabel={choice}
            variant="primary"
            onClose={onClose}
            onConfirm={async () => {
                await request.run(() =>
                    observe.mutateAsync({
                        requestId: request.requestId,
                        reason: choice,
                    })
                );
                onClose();
            }}
        >
            <Notice tone="neutral">
                Emergency stop on Edge
                <EdgeCommand action="off" />
            </Notice>
        </ConfirmDialog>
    );
}
