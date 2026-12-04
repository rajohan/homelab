import { queryRefresh } from "@homelab/ui";

import { DashboardError } from "./mcp";
import { miraActions } from "./miraActions";
import { miraChat } from "./miraChat";
import { miraDevices } from "./miraDevices";
import { miraWork } from "./miraWork";
import { monitoring } from "./monitoring";
import { operations } from "./operations";
import { updates } from "./updates";

/** Identify a server rejection that can be retried after fresh operator verification.
 * @param error - Failure returned by a dashboard procedure.
 * @returns Whether verification must precede the mutation.
 */
export function requiresStepUp(error: unknown) {
    return error instanceof DashboardError && error.message === "STEP_UP_REQUIRED";
}

/** Read the HTTP status supplied by the dashboard for this failure.
 * @param error - Rejection caught by a query or mutation.
 * @returns The status when available.
 */
export function dashboardErrorStatus(error: unknown): number | undefined {
    return error instanceof DashboardError ? error.status : undefined;
}

export const api = {
    mira: { ...miraActions, ...miraChat, ...miraDevices, ...miraWork },
    ...monitoring,
    ...operations,
    ...updates,
};

export const systemStatusQuery = {
    queryKey: ["system", "status"] as const,
    /**
     * Fetch the passive system status for the dashboard query cache.
     * @returns The current system status response.
     */
    queryFn: () => api.system.status.query(),
    staleTime: 30_000,
    ...queryRefresh("slow"),
    retry: 1,
};
