import type { MiraRun } from "@homelab/contracts/mira";
import type {
    MiraComputerAccessSummary,
    MiraComputerScope,
} from "@homelab/contracts/miraComputers";
import { useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";
import { useExpired } from "../operations/useExpired";
import { useOperation } from "../operations/useOperation";

/** Describe the immutable extent of a local computer grant, including older single-display sessions.
 * @param scope - Scope confirmed by the PC, or omitted for window-only clients.
 * @returns A short display name for status surfaces.
 */
export function computerScopeLabel(scope?: MiraComputerScope) {
    if (scope === "displays") return "Access to all displays";
    if (scope === "desktop") return "Access to the primary display";
    return "Access to one window";
}

/**
 * Observe only the selected run's owned requests; polling never requests or restores access.
 * @param run - Current run, absent before the operator sends a message.
 * @returns The newest request and freshness/error metadata for conservative presentation.
 */
export function useComputerAccess(run: MiraRun | null) {
    const runId = run?.id;
    const running = run?.state === "running" && !run.cancelRequested;
    const queryKey = ["operations", "mira", "computer-access", runId] as const;
    const query = useQuery({
        queryKey,
        queryFn: async ({ signal }) =>
            runId ? api.mira.computers.access.list.query({ runId }, { signal }) : [],
        ...(runId ? {} : { enabled: false }),
        staleTime: running ? 5000 : 10_000,
        refetchOnMount: "always",
        refetchInterval: (current) => {
            if (running) return 1000;
            const latest = current.state.data?.[0];
            return latest && !["stopped", "expired"].includes(latest.state)
                ? 5000
                : false;
        },
        retry: false,
    });
    const stop = useOperation((id: string, signal) =>
        api.mira.computers.access.stop.mutate({ id }, { signal })
    );
    const access = query.data?.[0];
    const expired = useExpired(query.dataUpdatedAt + (running ? 5000 : 10_000));
    const fresh = query.isSuccess && !expired;
    return {
        query,
        queryKey,
        access,
        fresh,
        stoppable:
            access && !["stopped", "expired"].includes(access.state) ? access : null,
        status: computerAccessLabel(access, run, fresh),
        stop,
    };
}

/**
 * Describe observed access without treating a cached badge as an execution permit.
 * @param access - Latest request, if one exists for this exact run.
 * @param run - Current conversation run state.
 * @param fresh - Whether the latest status read is recent and successful.
 * @returns A short user-visible status; actual commands recheck server and local authority.
 */
export function computerAccessLabel(
    access: MiraComputerAccessSummary | undefined,
    run: MiraRun | null,
    fresh: boolean
): string {
    if (access?.state === "stopped") return "Stopped";
    if (access?.state === "expired") return "Expired";
    if (!fresh) return "Status unavailable";
    if (!access) return "Not shared";
    // The run can finish before the access query observes the stop.
    if (access.automatic && !access.keepOpen && run?.state === "completed")
        return "Ending access";
    if (
        access.state === "unavailable" ||
        (!access.keepOpen && (run?.state !== "running" || run.cancelRequested))
    )
        return "Unavailable";
    if (access.state === "pending")
        return access.automatic ? "Starting" : "Awaiting local approval";
    return access.mode === "view" ? "View only" : "Control";
}

export type ComputerSharing = ReturnType<typeof useComputerAccess>;
