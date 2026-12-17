import type { TableSort } from "@homelab/contracts/tableSort";
import { useInfiniteQuery } from "@tanstack/react-query";
import { ScrollText, Shield } from "lucide-react";
import { useState } from "react";

import { FeedRow } from "../../../../components/Inventory/FeedRow";
import { Timestamp } from "../../../../components/Inventory/Timestamp";
import { SortedList } from "../../../../components/ScrollList/SortedList";
import { EmptyState, LoadingState, readFailed, RetryNotice } from "../../../../index";
import { queryRefresh } from "../../../../lib/queryRefresh";
import { listContinuation, sortedListQuery } from "../../../../lib/sortedListQuery";
import type { IdentityClient } from "../../api/IdentityClient";
import { SettingsSection } from "./SettingsSection";

function eventName(code: string) {
    return code
        .replaceAll("_", " ")
        .replaceAll(/\b(totp|mfa)\b/g, (word) => word.toUpperCase())
        .replaceAll(/\bwebauthn\b/g, "WebAuthn")
        .replace(/^./, (letter) => letter.toUpperCase());
}

/**
 * Load account-scoped activity in cursor pages as the reader scrolls.
 * @returns A responsive event list with automatic continuation and visible retry controls.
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
    if (events.length === 0 && readFailed(query)) content = <RetryNotice query={query} />;
    else if (query.isPending)
        content = <LoadingState label="Loading security activity…" />;
    else if (events.length === 0)
        content = <EmptyState message="No recent security activity." />;
    else
        content = (
            <SortedList
                label="Security activity"
                framed
                rows={events}
                sort={sort}
                onSortChange={setSort}
                getKey={(event) => event.id}
                fields={[
                    { value: "event", label: "Event" },
                    { value: "time", label: "Time" },
                ]}
                renderItem={(event) => (
                    <details className="group min-w-0">
                        <FeedRow
                            disclosure
                            render={(props) => (
                                <summary
                                    {...props}
                                    className={
                                        props.className +
                                        " list-none [&::-webkit-details-marker]:hidden"
                                    }
                                />
                            )}
                            icon={<Shield className="text-primary-400" />}
                            detail={
                                <Timestamp
                                    value={event.createdAt}
                                    className="text-xs leading-5 text-primary-400"
                                />
                            }
                        >
                            <span className="font-medium">
                                <span className="sr-only">Event details for </span>
                                {eventName(event.event)}
                            </span>
                        </FeedRow>
                        <div className="mx-3 mb-3 grid gap-1 rounded-lg bg-surface-heading p-3 text-xs wrap-anywhere text-primary-300">
                            <code>{event.event}</code>
                            <p>Event ID: {event.id}</p>
                        </div>
                    </details>
                )}
                continuation={listContinuation(query, "Loading more events…")}
            />
        );
    return (
        <SettingsSection
            listSort
            id="security-activity"
            title="Security activity"
            {...(events[0] && { description: `Account: ${events[0].account}` })}
            icon={ScrollText}
        >
            {content}
        </SettingsSection>
    );
}
