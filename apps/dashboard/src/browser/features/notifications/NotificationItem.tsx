import type { NotificationRecord } from "@homelab/contracts/notifications";
import { Badge, IconButton, OpenArrow, Timestamp } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import { CheckCheck, Mail, Trash2 } from "lucide-react";

import { useDetailLink } from "../../layout/detailLink";
import { resourceLabel } from "../operations/resourceLabel";
import { describeNotification, notificationTones } from "./describeNotification";
import { notificationTarget } from "./notificationTarget";

/**
 * Present one plain-text notification with personal acknowledgement controls.
 * @returns A compact, responsive notification card with safe internal navigation.
 */
export function NotificationItem({
    notification,
    pending,
    pendingAction,
    onAction,
    onNavigate,
}: {
    readonly notification: NotificationRecord;
    readonly pending: boolean;
    readonly pendingAction: "read" | "unread" | "dismiss" | undefined;
    readonly onAction: (id: string, action: "read" | "unread" | "dismiss") => void;
    readonly onNavigate: () => void;
}) {
    const detailLink = useDetailLink();
    const unread = notification.readAt === null;
    const target = notificationTarget(notification, detailLink);
    let destination: string | null = notification.destination;
    if (notification.restartBatchId) destination = "restart details";
    else if (notification.agentRunId) destination = "agent run";
    else if (notification.jobRunId) destination = "job details";
    const display = describeNotification(notification);
    let source = notification.source;
    if (notification.agentRunId) source = "Agent runs";
    else if (source.startsWith("automation:")) source = "Automation";
    else source = resourceLabel(source);
    const titleClass = unread
        ? "text-primary-50 font-semibold"
        : "text-primary-300 font-medium";
    return (
        <article
            aria-label={notification.title}
            className="border-t border-primary-700 px-1 py-3"
        >
            <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-primary-400">
                <Badge
                    tone={notificationTones[notification.severity]}
                    className="capitalize"
                >
                    {display.label === "Resolved" ? display.label : notification.severity}
                </Badge>
                {display.label === "Resolved" && (
                    <span className="sr-only">{notification.severity}</span>
                )}
                {unread && <span className="font-medium text-accent-300">Unread</span>}
                <span className="ms-auto">
                    <Timestamp value={notification.createdAt} />
                </span>
            </div>
            <div className="mt-1.5 flex items-center justify-between gap-2">
                <div className="min-w-0 flex-1">
                    <h3 className={`text-sm leading-snug wrap-anywhere ${titleClass}`}>
                        {target ? (
                            <Link
                                {...target}
                                hashScrollIntoView={false}
                                onClick={(event) => {
                                    if ("onClick" in target) target.onClick(event);
                                    onNavigate();
                                }}
                                title={notification.title}
                                aria-label={`${destination === "alerts" ? "Inspect incident" : "Open " + destination}: ${display.title}`}
                                className="arrow-link inline-block max-w-full rounded py-1 text-pretty text-accent-300 hover:text-link-hover focus-visible:outline-2 focus-visible:outline-accent-300"
                            >
                                {display.title}
                                <OpenArrow />
                            </Link>
                        ) : (
                            display.title
                        )}
                    </h3>
                    <p className="text-xs leading-relaxed wrap-anywhere text-primary-300">
                        {display.detail}
                        {display.detail && <span aria-hidden="true"> · </span>}
                        <span className="text-primary-400">{source}</span>
                    </p>
                </div>
                <div className="flex shrink-0 items-center gap-1">
                    <IconButton
                        busy={pendingAction === (unread ? "read" : "unread")}
                        icon={unread ? CheckCheck : Mail}
                        label={`${unread ? "Mark read" : "Mark unread"}: ${notification.title}`}
                        disabled={pending}
                        onClick={() =>
                            onAction(notification.id, unread ? "read" : "unread")
                        }
                    />
                    <IconButton
                        busy={pendingAction === "dismiss"}
                        icon={Trash2}
                        label={`Delete notification: ${notification.title}`}
                        disabled={pending}
                        onClick={() => onAction(notification.id, "dismiss")}
                        variant="danger"
                    />
                </div>
            </div>
        </article>
    );
}
