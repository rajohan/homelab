import type { NotificationBulkInput } from "@homelab/contracts/notifications";
import { ConfirmDialog, Popover, queryRefresh } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Bell } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { NotificationPanel } from "./NotificationPanel";
import { notificationQueryKey } from "./queries";
import { useSoundEvent, useSounds } from "./sounds";
import { useNotificationActions } from "./useNotificationActions";

/**
 * Keep the notification count current without mounting or fetching full history.
 * @returns The global inbox trigger with an explicit unavailable state on read failures.
 */
export function NotificationCenter() {
    const sounds = useSounds();
    const actions = useNotificationActions();
    const [clear, setClear] = useState<NotificationBulkInput>();
    const query = useQuery({
        queryKey: [...notificationQueryKey, "count"],
        queryFn: ({ signal }) => api.notifications.list.query({ limit: 0 }, { signal }),
        ...queryRefresh("normal"),
        refetchIntervalInBackground: sounds.enabled && sounds.notification,
        retry: false,
    });
    useSoundEvent("notification", query.data && (query.data.through ?? "0"));
    const count = query.isError ? undefined : query.data?.unreadCount;
    const countLabel =
        count === undefined ? "Notifications, loading" : `Notifications, ${count} unread`;
    const label = query.isError ? "Notifications, unread count unavailable" : countLabel;
    const inbox = (
        <Popover
            label={label}
            layout="feed"
            panelClassName="shell-feed"
            trigger={
                <>
                    <Bell size={20} aria-hidden="true" />
                    {count !== undefined && count > 0 && (
                        <span
                            aria-hidden="true"
                            className="absolute top-0 right-0 min-w-4 rounded-full bg-accent-600 px-1 text-center text-xs leading-4 font-semibold text-white"
                        >
                            {count > 99 ? "99+" : count}
                        </span>
                    )}
                    {query.isError && (
                        <span
                            aria-hidden="true"
                            className="absolute top-1 right-1 size-2 rounded-full bg-amber-400"
                        />
                    )}
                </>
            }
        >
            {({ close }) => (
                <NotificationPanel
                    actions={actions}
                    onClose={close}
                    onClear={(input) => {
                        close();
                        setClear(input);
                    }}
                />
            )}
        </Popover>
    );
    // A modal closes native auto popovers, unmounting the inbox. Keep its
    // confirmation and the original publication cursor outside that subtree.
    return (
        <>
            {inbox}
            {clear && (
                <ConfirmDialog
                    title="Clear read notifications?"
                    description={
                        clear.severity
                            ? `Remove read notifications marked “${clear.severity}” from your inbox.`
                            : "Remove all read notifications from your inbox."
                    }
                    confirmLabel="Clear read"
                    onClose={() => {
                        actions.bulk.reset();
                        setClear(undefined);
                    }}
                    onConfirm={async () => {
                        await actions.bulk.mutateAsync(clear);
                        setClear(undefined);
                    }}
                />
            )}
        </>
    );
}
