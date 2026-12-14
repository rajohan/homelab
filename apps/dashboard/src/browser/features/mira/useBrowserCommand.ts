import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { browserAddressRejected } from "@homelab/contracts/miraBrowser";
import { IdentityError } from "@homelab/ui/identity/client";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";

import { api, requiresStepUp } from "../../api/client";
import { DashboardError } from "../../api/mcp";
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
    type Operation = ToolContracts["browser_command"]["input"]["operation"];
    const [progress, setProgress] = useState<{
        action:
            | Operation["method"]
            | Extract<Operation, { method: "tabs" }>["input"]["action"];
        closingTab?: string;
    }>();
    const [error, setError] = useState<Error | null>(null);
    useEffect(
        () => () => {
            lifetime.current?.abort();
        },
        []
    );
    const mutate = (input: ToolContracts["browser_command"]["input"]) => {
        if (pending.current) return false;
        pending.current = true;
        const operation = input.operation;
        setProgress(
            operation.method === "tabs"
                ? {
                      action: operation.input.action,
                      ...(operation.input.action === "close" && {
                          closingTab: operation.input.tabId,
                      }),
                  }
                : { action: operation.method }
        );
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
                            error instanceof DashboardError &&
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
                setProgress(undefined);
                lifetime.current = null;
            });
        return true;
    };
    return {
        mutate,
        isPending: progress !== undefined,
        pendingAction: progress?.action,
        closingTab: progress?.closingTab,
        error,
    };
}
