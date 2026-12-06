import { type HttpContracts, httpOperations } from "@homelab/contracts/generated/http";
import { checkTerminalTargetsOutput } from "@homelab/contracts/generated/httpValidators";
import { queryRefresh } from "@homelab/ui";
import { queryOptions } from "@tanstack/react-query";

import { DashboardError } from "../../api/mcp";

export type TerminalCatalog = HttpContracts["terminalTargets"]["output"];

async function readCatalog(signal: AbortSignal): Promise<TerminalCatalog> {
    const response = await fetch(httpOperations.terminalTargets.path, {
        method: httpOperations.terminalTargets.method,
        credentials: "same-origin",
        cache: "no-store",
        headers: { "X-Homelab-Passive": "1" },
        signal,
    });
    if (!response.ok)
        throw new DashboardError(
            response.status === 401
                ? "Sign in to continue."
                : "The terminal host is unavailable.",
            response.status
        );
    const catalog: unknown = await response.json();
    if (!checkTerminalTargetsOutput(catalog))
        throw new Error("Invalid terminal catalog.");
    return catalog;
}

export const terminalCatalogQuery = queryOptions({
    queryKey: ["operations", "terminal-catalog"],
    queryFn: ({ signal }) => readCatalog(signal),
    ...queryRefresh("slow"),
    retry: false,
});
