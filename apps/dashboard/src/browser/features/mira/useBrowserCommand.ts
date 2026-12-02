import {
    browserAddressRejected,
    type miraBrowserHumanCommandSchema,
} from "@homelab/contracts/miraBrowser";
import { IdentityError } from "@homelab/ui/identity/client";
import { useQueryClient } from "@tanstack/react-query";
import { TRPCClientError } from "@trpc/client";
import { useEffect, useRef, useState } from "react";
import type * as v from "valibot";

import { api, requiresStepUp } from "../../api/client";
import { useIdentityClient } from "../../identity/IdentityClientContext";

/**
 * Send private operator input without retaining its variables in the mutation cache.
 * @returns Pending/error state and an explicit one-shot sender; network errors are never replayed.
 */
export function useBrowserCommand() {
    const identity = useIdentityClient();
    const queries = useQueryClient();
    const pending = useRef(false);
    const lifetime = useRef<AbortController | null>(null);
    const [pendingMethod, setPendingMethod] =
        useState<
            v.InferOutput<typeof miraBrowserHumanCommandSchema>["operation"]["method"]
        >();
    const [error, setError] = useState<Error | null>(null);
    useEffect(
        () => () => {
            lifetime.current?.abort();
        },
        []
    );
    const mutate = (input: v.InferOutput<typeof miraBrowserHumanCommandSchema>) => {
        if (pending.current) return false;
        pending.current = true;
        setPendingMethod(input.operation.method);
        setError(null);
        const controller = new AbortController();
        lifetime.current = controller;
        void identity
            .verifiedOperation(
                (signal) =>
                    api.mira.browser.command.mutate(input, {
                        signal: AbortSignal.any([signal, controller.signal]),
                    }),
                requiresStepUp,
                controller.signal
            )
            .then(
                () => {
                    void queries.invalidateQueries({
                        queryKey: ["operations", "mira", "browser-console", input.id],
                    });
                    return null;
                },
                (error: unknown) => {
                    if (error instanceof IdentityError && error.code === "CANCELLED")
                        return;
                    setError(
                        new Error(
                            error instanceof TRPCClientError &&
                                error.message === browserAddressRejected
                                ? browserAddressRejected
                                : "The command could not be confirmed. Refresh the browser status before continuing; do not repeat the input."
                        )
                    );
                    void queries.invalidateQueries({
                        queryKey: ["operations", "mira", "browser-console", input.id],
                    });
                }
            )
            .finally(() => {
                pending.current = false;
                setPendingMethod(undefined);
                lifetime.current = null;
            });
        return true;
    };
    return { mutate, isPending: pendingMethod !== undefined, pendingMethod, error };
}
