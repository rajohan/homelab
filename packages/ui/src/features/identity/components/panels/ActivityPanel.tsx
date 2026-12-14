import type { TableSort } from "@homelab/contracts/tableSort";
import { useInfiniteQuery } from "@tanstack/react-query";
import { RotateCw, ScrollText } from "lucide-react";
import { useState } from "react";

import { type DataColumn, DataTable } from "../../../../components/DataTable/DataTable";
import { Button, ErrorNotice, LoadingState } from "../../../../index";
import { formatDateTimeParts } from "../../../../lib/formatDateTime";
import { queryRefresh } from "../../../../lib/queryRefresh";
import { listContinuation, sortedListQuery } from "../../../../lib/sortedListQuery";
import type { IdentityClient } from "../../api/IdentityClient";
import type { ActivityPage } from "../../api/schemas";
import { SettingsSection } from "./SettingsSection";

type Event = ActivityPage["events"][number];
function eventName(code: string) {
    return code
        .replaceAll("_", " ")
        .replaceAll(/\b(totp|mfa)\b/g, (word) => word.toUpperCase())
        .replaceAll(/\bwebauthn\b/g, "WebAuthn")
        .replace(/^./, (letter) => letter.toUpperCase());
}

const columns: readonly DataColumn<Event>[] = [
    {
        id: "event",
        mobile: "title",
        sortValue: (event) => event.event,
        label: "Event",
        render: (event) => <span className="font-medium">{eventName(event.event)}</span>,
    },
    {
        id: "time",
        mobile: "wide",
        hideLabel: "mobile",
        sortValue: (event) => event.createdAt,
        label: "Time",
        render: (event) => {
            const [date, time] = formatDateTimeParts(event.createdAt);
            return (
                <time
                    dateTime={event.createdAt}
                    className="flex flex-wrap gap-x-2 tabular-nums"
                >
                    {date}
                    <span className="block text-primary-400">{time}</span>
                </time>
            );
        },
    },
    {
        id: "details",
        mobile: "wide",
        hideLabel: "mobile",
        label: "Details",
        render: (event) => (
            <details className="text-xs text-primary-400">
                <summary className="min-h-11 cursor-pointer rounded-md py-3 text-sm text-accent-300 hover:text-accent-200 focus-visible:outline-offset-0">
                    Event details
                    <span className="sr-only">
                        {" "}
                        for {eventName(event.event)} at {event.createdAt}
                    </span>
                </summary>
                <code className="mt-2 block">{event.event}</code>
                <p className="mt-1">Event ID: {event.id}</p>
            </details>
        ),
    },
];

/**
 * Load account-scoped activity in cursor pages as the reader scrolls.
 * @returns A responsive audit table with automatic continuation and visible retry controls.
 */
export function ActivityPanel({
    client,
    accountId,
}: {
    readonly client: IdentityClient;
    readonly accountId: string;
}) {
    const [sort, setSort] = useState<TableSort | null>(null);
    const query = useInfiniteQuery({
        ...sortedListQuery<string>(["identity", "activity", accountId], sort),
        queryFn: ({ pageParam, signal }) =>
            client.activity(pageParam ?? null, signal, sort),
        retry: false,
        ...queryRefresh("slow"),
    });
    const events = [
        ...new Map(
            query.data?.pages
                .flatMap((page) => page.events)
                .map((event) => [event.id, event])
        ).values(),
    ];
    let content;
    if (query.isPending) content = <LoadingState label="Loading security activity…" />;
    else if (query.isError && !query.data)
        content = (
            <div className="space-y-3">
                <ErrorNotice error={query.error} />
                <Button
                    icon={RotateCw}
                    size="sm"
                    variant="secondary"
                    onClick={() => void query.refetch()}
                >
                    Try again
                </Button>
            </div>
        );
    else if (events.length === 0)
        content = (
            <p className="text-sm text-primary-400">No recent security activity.</p>
        );
    else
        content = (
            <DataTable
                compact
                label="Security activity"
                rows={events}
                sort={sort}
                onSortChange={setSort}
                getKey={(event) => event.id}
                columns={columns}
                continuation={listContinuation(query, "Loading more events…")}
            />
        );
    return (
        <SettingsSection
            tableSort
            id="security-activity"
            title="Security activity"
            {...(events[0] && { description: `Account: ${events[0].account}` })}
            icon={ScrollText}
        >
            {content}
        </SettingsSection>
    );
}
