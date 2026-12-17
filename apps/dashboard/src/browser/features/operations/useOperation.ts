import { isCancellation } from "@homelab/ui";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useLayoutEffect, useRef } from "react";

import { requiresStepUp } from "../../api/client";
import { useIdentityClient } from "../../identity/IdentityClientContext";

/**
 * Run an explicit user action with shared step-up and invalidate operational read models.
 * @param operation - Typed API operation; retries are limited to explicit proof rejections.
 * @param onAccepted - Optional UI acknowledgement after the operation succeeds.
 * @param verificationLifetime - Current state generation for actions that another operator view can complete.
 * @returns Mutation state and controls without automatic network-error replay.
 */
export function useOperation<T, R>(
    operation: (input: T, signal: AbortSignal) => Promise<R>,
    onAccepted?: () => void,
    verificationLifetime?: () => AbortSignal | undefined
) {
    const identity = useIdentityClient();
    const queries = useQueryClient();
    const trigger = useRef<HTMLButtonElement | null>(null);
    const mutation = useMutation({
        onMutate: () => {
            trigger.current =
                document.activeElement instanceof HTMLButtonElement
                    ? document.activeElement
                    : null;
        },
        mutationFn: (input: T) =>
            identity.verifiedOperation(
                (signal) => operation(input, signal),
                requiresStepUp,
                verificationLifetime?.()
            ),
        onSuccess: () => {
            // Show an accepted run immediately; unrelated read-model refreshes may be slow.
            void queries.invalidateQueries({ queryKey: ["operations"] });
            onAccepted?.();
        },
        retry: false,
    });
    const { error, isPending } = mutation;
    useLayoutEffect(() => {
        if (isPending) return;
        // The dialog cannot restore focus while its trigger is disabled by the pending operation.
        const button = trigger.current;
        trigger.current = null;
        if (!isCancellation(error) || !button) return;
        // A nested verification dialog may first return focus to its parent dialog.
        // Let it finish closing without taking focus from any newly chosen control.
        const frame = requestAnimationFrame(() => {
            const active = document.activeElement;
            if (
                button.isConnected &&
                (active === document.body ||
                    active === button.closest('dialog[open], [role="dialog"]'))
            ) {
                button.focus({ preventScroll: true });
                button.scrollIntoView({ block: "nearest" });
            }
        });
        return () => cancelAnimationFrame(frame);
    }, [error, isPending]);
    return mutation;
}
