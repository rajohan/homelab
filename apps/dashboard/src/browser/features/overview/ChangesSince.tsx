import {
    EmptyState,
    IconButton,
    Inspector,
    LoadingState,
    QueryStatus,
    ScrollList,
    SectionPanel,
} from "@homelab/ui";
import { BellRing, History, Maximize2 } from "lucide-react";
import { lazy, Suspense, useEffect, useState } from "react";

import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { ChangeRow } from "../operator/ChangeRow";
import { useChangeFeed, useVisit } from "../operator/useChangeFeed";
import { RecentActivity } from "./RecentActivity";
import type { OverviewReadings } from "./useOverviewReadings";

const ChangeInspector = lazy(async () => {
    const module = await import("../operator/ChangeInspector");
    return { default: module.ChangeInspector };
});

/** Lead with operations since the last visible Overview, retaining the notification feed as a separate choice.
 * @param props - Existing notification source and dashboard connection state.
 * @returns A bounded summary and an optional full history inspector. */
export function ChangesSince({
    recent,
    disconnected,
}: Pick<OverviewReadings, "recent" | "disconnected">) {
    const [notifications, setNotifications] = useState(false);
    const [expanded, show] = useInspectorSelection<true>();
    const { since, known, key } = useVisit();
    const { query, rows } = useChangeFeed(since, "all", "", true);
    const asOf = query.data?.pages[0]?.asOf;
    useEffect(() => {
        if (!key || !asOf || query.isError || document.visibilityState !== "visible")
            return;
        try {
            const last = localStorage.getItem(key);
            if (!last || !(Date.parse(last) >= Date.parse(asOf)))
                localStorage.setItem(key, asOf);
        } catch {
            // A browser without persistent storage can still browse the full history.
        }
    }, [key, asOf, query.isError]);
    if (disconnected && rows.length === 0 && !recent.data?.notifications.length)
        return null;
    const close = () => show(undefined);
    const title = known ? "Since last visit" : "Last 24 hours";
    return (
        <>
            <SectionPanel
                className="overview-changes"
                icon={notifications ? BellRing : History}
                title={notifications ? "Notifications" : title}
                actions={
                    <div className="flex items-center gap-1">
                        <IconButton
                            label={
                                notifications
                                    ? "Show changes"
                                    : "Show recent notifications"
                            }
                            icon={notifications ? History : BellRing}
                            onClick={() => setNotifications(!notifications)}
                        />
                        <IconButton
                            label="Open change history"
                            icon={Maximize2}
                            onClick={() => show(true)}
                        />
                    </div>
                }
            >
                {notifications ? (
                    <RecentActivity recent={recent} disconnected={disconnected} />
                ) : (
                    <>
                        {query.isError && (
                            <QueryStatus query={query} label="Loading changes…" />
                        )}
                        {rows.length > 0 ? (
                            <ScrollList
                                className="overview-feed rounded-none"
                                itemClassName="border-t border-primary-700 pb-0 data-[index=0]:border-t-0"
                                label={title}
                                bounded
                                rows={rows}
                                getKey={(row) => row.kind + row.id}
                                renderItem={(row) => <ChangeRow row={row} />}
                            />
                        ) : (
                            <>
                                {query.isPending && (
                                    <QueryStatus query={query} label="Loading changes…" />
                                )}
                                {query.isSuccess && (
                                    <EmptyState message="No changes recorded in this period." />
                                )}
                            </>
                        )}
                    </>
                )}
            </SectionPanel>
            {expanded && (
                <Suspense
                    fallback={
                        <Inspector
                            title="Change history"
                            icon={History}
                            returnTo="overview"
                            onClose={close}
                        >
                            <LoadingState label="Loading change history…" />
                        </Inspector>
                    }
                >
                    <ChangeInspector since={since} known={known} onClose={close} />
                </Suspense>
            )}
        </>
    );
}
