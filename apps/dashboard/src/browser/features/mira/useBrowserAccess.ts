import type { MiraRun } from "@homelab/contracts/mira";
import type { MiraBrowserAccessSummary } from "@homelab/contracts/miraBrowser";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";

import { api } from "../../api/client";

/**
 * Observe the conversation's open browser across turns without changing control.
 * @param conversationId - The chat open in this panel.
 * @param run - Latest run, used to poll more frequently while Mira is working.
 * @returns The newest request and freshness/error metadata for conservative presentation.
 */
export function useBrowserAccess(conversationId: string, run: MiraRun | null) {
    const running = run?.state === "running" && !run.cancelRequested;
    const [now, setNow] = useState(Date.now);
    useEffect(() => {
        const timer = setInterval(() => setNow(Date.now()), 1000);
        return () => clearInterval(timer);
    }, []);
    const query = useQuery({
        queryKey: ["operations", "mira", "browser-access", conversationId],
        queryFn: ({ signal }) =>
            api.mira.browser.list.query({ conversationId }, { signal }),
        refetchInterval: (current) => {
            if (running) return 1000;
            const latest = current.state.data?.[0];
            return latest && !["closed"].includes(latest.state) ? 5000 : false;
        },
        retry: false,
    });
    return {
        ...query,
        now,
        fresh:
            !query.error &&
            !query.isPending &&
            now - query.dataUpdatedAt < (running ? 5000 : 10_000),
    };
}

/**
 * Describe observed access without treating a cached badge as an execution permit.
 * @param access - Current browser, if one exists in the conversation.
 * @param fresh - Whether the latest status read is recent and successful.
 * @returns A short user-visible status; actual commands recheck server and local authority.
 */
export function browserAccessLabel(
    access: MiraBrowserAccessSummary | undefined,
    fresh: boolean
): string {
    if (access?.state === "closed") return "Stopped";
    if (access?.state === "stopping") return "Stopping";
    if (!fresh) return "Status unavailable";
    if (!access) return "Not running";
    if (access.state === "unavailable") return "Unavailable";
    if (access.state === "held") return "Your control";
    if (access.state === "pending") return "Starting";
    return access.mode === "view" ? "View only" : "Active";
}
