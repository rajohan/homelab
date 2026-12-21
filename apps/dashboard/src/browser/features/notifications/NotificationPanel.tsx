import type {
    NotificationBulkInput,
    NotificationFilter,
    NotificationSeverity,
} from "@homelab/contracts/notifications";
import {
    ActionGroup,
    ActivityPanel,
    Button,
    ChoiceBar,
    EmptyState,
    ErrorNotice,
    listContinuation,
    LoadingState,
    Notice,
    readFailed,
    RetryNotice,
    ScrollList,
    Select,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Bell, CheckCheck, Trash2 } from "lucide-react";
import { useState } from "react";

import { NotificationItem } from "./NotificationItem";
import { notificationHistoryOptions } from "./queries";
import type { useNotificationActions } from "./useNotificationActions";

/**
 * Browse and acknowledge a bounded notification inbox with server-side filters.
 * @returns Cursor-paginated history with actions scoped to the current filter.
 */
export function NotificationPanel({
    actions,
    onClose,
    onClear,
}: {
    readonly actions: ReturnType<typeof useNotificationActions>;
    readonly onClose: () => void;
    readonly onClear: (input: NotificationBulkInput) => void;
}) {
    const [state, setState] = useState<NotificationFilter["state"]>("all");
    const [severity, setSeverity] = useState<NotificationSeverity | "all">("all");
    const filters = { state, ...(severity === "all" ? {} : { severity }) };
    const query = useInfiniteQuery(notificationHistoryOptions(filters));
    const latest = query.data?.pages[0];
    const rows = [
        ...new Map(
            (query.data?.pages.flatMap((page) => page.notifications) ?? []).map((row) => [
                row.id,
                row,
            ])
        ).values(),
    ];
    const input =
        !query.isError && latest?.through
            ? { through: latest.through, ...(severity === "all" ? {} : { severity }) }
            : undefined;
    const failed = readFailed(query);
    const countStatus = failed ? "Counts unavailable" : "Loading notification counts…";
    return (
        <ActivityPanel
            title="Notifications"
            icon={Bell}
            onClose={onClose}
            summary={latest ? undefined : countStatus}
            feed={{
                controls: (
                    <div className="flex flex-wrap items-center gap-2">
                        <div className="min-w-0 flex-[1_1_max-content]">
                            <ChoiceBar
                                fullWidth
                                size="field"
                                label="Notification read state"
                                value={state}
                                onChange={setState}
                                options={[
                                    {
                                        value: "all",
                                        label: "All",
                                        count: latest
                                            ? latest.unreadCount + latest.readCount
                                            : "—",
                                    },
                                    {
                                        value: "unread",
                                        label: "Unread",
                                        count: latest?.unreadCount ?? "—",
                                    },
                                    {
                                        value: "read",
                                        label: "Read",
                                        count: latest?.readCount ?? "—",
                                    },
                                ]}
                            />
                        </div>
                        <div className="min-w-0 flex-auto">
                            <Select
                                label="Notification severity"
                                value={severity}
                                onChange={setSeverity}
                                options={[
                                    { value: "all", label: "All severities" },
                                    { value: "info", label: "Info" },
                                    { value: "success", label: "Success" },
                                    { value: "warning", label: "Warning" },
                                    { value: "error", label: "Error" },
                                ]}
                            />
                        </div>
                    </div>
                ),
                footer: (
                    <ActionGroup>
                        <Button
                            variant="secondary"
                            disabled={
                                state === "unread" ||
                                actions.pending ||
                                !input ||
                                !latest?.readCount
                            }
                            onClick={() => {
                                if (input) onClear({ ...input, action: "dismissRead" });
                            }}
                        >
                            <Trash2 size={16} aria-hidden="true" />
                            Clear read
                        </Button>
                        <Button
                            busy={
                                actions.bulk.isPending &&
                                actions.bulk.variables?.action === "read"
                            }
                            busyLabel="Marking as read…"
                            disabled={
                                state === "read" ||
                                actions.pending ||
                                !input ||
                                !latest?.unreadCount
                            }
                            onClick={() => {
                                if (input)
                                    actions.bulk.mutate({ ...input, action: "read" });
                            }}
                        >
                            <CheckCheck size={16} aria-hidden="true" />
                            Mark all as read
                        </Button>
                    </ActionGroup>
                ),
            }}
        >
            <div className="space-y-3 p-3 empty:hidden sm:p-4">
                {(actions.acknowledge.error || actions.bulk.error) && (
                    <ErrorNotice
                        error={actions.acknowledge.error ?? actions.bulk.error}
                    />
                )}
                {query.isPending && !failed && (
                    <LoadingState label="Loading notifications…" />
                )}
                {!latest && failed && (
                    <RetryNotice query={query}>
                        <Notice tone="danger">Could not load notifications.</Notice>
                    </RetryNotice>
                )}
                {!query.isPending && !query.isError && rows.length === 0 && (
                    <EmptyState compact icon={Bell} title="No matching notifications." />
                )}
            </div>
            {latest && (rows.length > 0 || query.isError) && (
                <ScrollList
                    label="Notification history"
                    itemClassName="border-t border-primary-700 pb-0 data-[index=0]:border-t-0"
                    rows={rows}
                    getKey={(row) => row.id}
                    renderItem={(notification) => (
                        <NotificationItem
                            notification={notification}
                            pending={actions.pending}
                            pendingAction={
                                actions.acknowledge.isPending &&
                                actions.acknowledge.variables?.id === notification.id
                                    ? actions.acknowledge.variables.action
                                    : undefined
                            }
                            onNavigate={onClose}
                            onAction={(id, action) =>
                                actions.acknowledge.mutate({ id, action })
                            }
                        />
                    )}
                    className="rounded-none"
                    continuation={listContinuation(query, "Loading older notifications…")}
                />
            )}
        </ActivityPanel>
    );
}
