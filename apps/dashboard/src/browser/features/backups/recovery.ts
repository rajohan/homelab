import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { queryRefresh } from "@homelab/ui";
import { queryOptions } from "@tanstack/react-query";

import { api } from "../../api/client";

export type Readiness = ToolContracts["ops_backups_recovery"]["unpagedOutput"][number];
export const recoveryQuery = queryOptions({
    queryKey: ["operations", "backups", "recovery"],
    queryFn: ({ signal }) => api.backups.recovery.query(undefined, { signal }),
    ...queryRefresh("normal"),
    retry: false,
});

/** Prioritize actionable failures before incomplete evidence and recorded partial exercises.
 * @param row - Verification of the latest copy and separate host observations.
 * @returns A short description of the most important open check, its badge tone and display order. */
export function recoveryPriority(row: Readiness) {
    const { inputs, backup, verification } = row;
    if (backup === "failed" || verification === "failed")
        return {
            rank: 0,
            label: backup === "failed" ? "Backup failed" : "Verification failed",
            tone: "danger",
        } as const;
    if (backup === "overdue" || backup === "disabled")
        return {
            rank: 1,
            label: backup === "overdue" ? "Overdue" : "Disabled",
            tone: "warning",
        } as const;
    if (row.catalogCurrent && !row.latestAt)
        return { rank: 1, label: "No current copy", tone: "warning" } as const;
    if (inputs?.runtime === false || inputs?.external === false)
        return { rank: 1, label: "Check inputs", tone: "warning" } as const;
    if (inputs?.alignment === "drift" || inputs?.alignment === "restart")
        return {
            rank: 1,
            label: inputs.alignment === "drift" ? "Config drift" : "Restart pending",
            tone: "warning",
        } as const;
    if (verification === "unverified")
        return { rank: 2, label: "Unverified", tone: "warning" } as const;
    if (
        !row.host ||
        !row.catalogCurrent ||
        backup !== "healthy" ||
        !verification ||
        !inputs?.external ||
        !inputs.runtime ||
        inputs.alignment !== "current"
    )
        return { rank: 3, label: "Incomplete", tone: "neutral" } as const;
    if (!row.exercise) return { rank: 4, label: "No drill", tone: "neutral" } as const;
    return { rank: 5, label: "Partial drill", tone: "info" } as const;
}
