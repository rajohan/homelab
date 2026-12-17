import {
    Badge,
    EmptyState,
    ErrorNotice,
    EventTimeline,
    LoadingState,
    OpenArrow,
} from "@homelab/ui";
import { Link } from "@tanstack/react-router";

import { useDetailLink } from "../../layout/detailLink";
import {
    describeNotification,
    notificationTones,
} from "../notifications/describeNotification";
import { notificationTarget } from "../notifications/notificationTarget";
import type { OverviewReadings } from "./useOverviewReadings";

/** Display recent activity from the signed-in operator's notification inbox, without acknowledging entries.
 * @param props - Recent notices and whether the page already reports the read failure.
 * @returns A time-ordered list with links to the reported destinations.
 */
export function RecentActivity({
    recent: query,
    disconnected,
}: Pick<OverviewReadings, "recent" | "disconnected">) {
    const detailLink = useDetailLink();
    const rows = query.data?.notifications ?? [];
    if (disconnected && rows.length === 0) return null;
    return (
        <>
            {query.isPending && <LoadingState label="Loading recent activity…" />}
            {!disconnected && query.isError && <ErrorNotice error={query.error} />}
            {query.isSuccess && rows.length === 0 && (
                <EmptyState message="No recent notifications." />
            )}
            {rows.length > 0 && (
                <div>
                    <div className="overview-feed overflow-y-auto ps-2">
                        <EventTimeline
                            presentation="feed"
                            events={rows.map((n) => {
                                const target = notificationTarget(n, detailLink);
                                const { title, label, detail } = describeNotification(n);
                                return {
                                    id: n.id,
                                    time: n.createdAt,
                                    tone: notificationTones[n.severity],
                                    badge: label && (
                                        <Badge tone={notificationTones[n.severity]}>
                                            {label}
                                        </Badge>
                                    ),
                                    detail,
                                    title: target ? (
                                        <Link
                                            title={n.title}
                                            className="arrow-link -my-1 inline-block max-w-full rounded-sm py-1 text-pretty text-accent-300 hover:text-link-hover focus-visible:outline-2 focus-visible:outline-accent-300"
                                            {...target}
                                            hashScrollIntoView={false}
                                        >
                                            {title}
                                            <OpenArrow />
                                        </Link>
                                    ) : (
                                        title
                                    ),
                                };
                            })}
                        />
                    </div>
                </div>
            )}
        </>
    );
}
