import type { NotificationRecord } from "@homelab/contracts/notifications";
import { linkOptions } from "@tanstack/react-router";

import type { useDetailLink } from "../../layout/detailLink";

/** Link first-party notifications to their recorded detail view.
 * @param notice - The delivered notification, including its immutable source and public destination.
 * @param detailLink - Open a single record in the current workspace.
 * @returns An internal route or null for an informational message with no destination.
 */
export function notificationTarget(
    notice: NotificationRecord,
    detailLink: ReturnType<typeof useDetailLink>
) {
    if (!notice.destination) return null;
    if (notice.destination === "applications")
        return linkOptions({
            to: "/infrastructure",
            hash: "applications",
        });
    if (notice.source === "maintenance" && notice.destination === "jobs")
        return notice.restartBatchId
            ? detailLink({ kind: "restart", id: notice.restartBatchId })
            : linkOptions({ to: "/updates", hash: "maintenance" });
    if (notice.destination === "calendar" && notice.calendarEventId)
        return detailLink({ kind: "event", id: notice.calendarEventId });
    if (notice.source === "mira" && notice.destination === "reports" && notice.reportId)
        return detailLink({ kind: "report", id: notice.reportId });
    if (notice.source === "mira" && notice.agentRunId)
        return detailLink({ kind: "agent", id: notice.agentRunId });
    if (notice.destination === "jobs" && notice.jobRunId)
        return detailLink({ kind: "job", id: notice.jobRunId });
    if (notice.source === "alerts" && notice.destination === "alerts")
        return detailLink({
            kind: "notice",
            id: notice.id,
            view: notice.severity === "success" ? "resolved" : "current",
        });
    return linkOptions({ to: `/${notice.destination}` as const });
}
