import type { TableSort } from "@homelab/contracts/tableSort";
import { useInfiniteQuery } from "@tanstack/react-query";
import {
    AppWindow,
    Fingerprint,
    KeyRound,
    ListFilter,
    Mail,
    Monitor,
    ScrollText,
    Shield,
    ShieldAlert,
    Smartphone,
    Ticket,
} from "lucide-react";
import { useState } from "react";

import {
    EmptyState,
    FeedRow,
    InventoryToolbar,
    listContinuation,
    queryRefresh,
    QueryStatus,
    ScrollList,
    Select,
    SortControl,
    sortedListQuery,
    Timestamp,
} from "../../../../index";
import type { IdentityClient } from "../../api/IdentityClient";
import type { ActivityCategory } from "../../api/schemas";

const names = new Map([
    ["password_login", "Password accepted"],
    ["password_login_failed", "Password sign-in failed"],
    ["password_proof_failed", "Password verification failed"],
    ["password_reauthenticated", "Password verified again"],
    ["totp_failed", "Authenticator code failed"],
    ["totp_verified", "Authenticator code verified"],
    ["totp_enrolled", "Authenticator app added"],
    ["webauthn_verified", "Security key verified"],
    ["webauthn_enrolled", "Security key added"],
    ["unsupported_webauthn_replaced", "Unsupported security key replaced"],
    ["security_key_failed", "Security key verification failed"],
    ["operator_mfa_recovery", "Operator reset two-step verification"],
    ["operator_password_recovery", "Operator reset password"],
    ["recovery_code_failed", "Recovery code failed"],
    ["recovery_codes_rotated", "Recovery codes replaced"],
    ["factor_removed", "Security method removed"],
]);

function eventIcon(code: string) {
    if (code.endsWith("_failed")) return ShieldAlert;
    if (code.startsWith("application_")) return AppWindow;
    if (code.includes("session")) return Monitor;
    if (code.startsWith("email_")) return Mail;
    if (code.includes("webauthn")) return Fingerprint;
    if (code.startsWith("totp_")) return Smartphone;
    if (code.startsWith("recovery_") || code.endsWith("_recovery")) return Ticket;
    if (code.startsWith("password_")) return KeyRound;
    return Shield;
}

/** Read fresh, account-scoped history in pages, with the same filter and sort on every page.
 * @param props - Auth client and the account ID that partitions cached history.
 * @returns A single scrollable event list with exact identifiers in each disclosure.
 */
export function ActivityPanel({
    client,
    accountId,
}: {
    readonly client: IdentityClient;
    readonly accountId: string;
}) {
    const [sort, setSort] = useState<TableSort | null>(null);
    const [category, setCategory] = useState<ActivityCategory | "all">("all");
    const query = useInfiniteQuery({
        ...sortedListQuery<string>(["identity", "activity", accountId, category], sort),
        queryFn: ({ pageParam, signal }) =>
            client.activity(
                pageParam ?? null,
                signal,
                sort,
                category === "all" ? undefined : category
            ),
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
    return (
        <>
            <InventoryToolbar
                icon={ScrollText}
                title="Security activity"
                filter={
                    <Select
                        icon={ListFilter}
                        label="Filter security activity"
                        value={category}
                        onChange={setCategory}
                        options={[
                            { value: "all", label: "All events" },
                            { value: "failures", label: "Failed attempts" },
                            { value: "methods", label: "Security methods" },
                            { value: "passwords", label: "Passwords" },
                            { value: "sessions", label: "Sessions" },
                            { value: "recovery", label: "Account recovery" },
                            { value: "applications", label: "App access" },
                        ]}
                    />
                }
                order={
                    <SortControl
                        label="security activity"
                        sort={sort}
                        onChange={setSort}
                        onReset={() => setSort(null)}
                        options={[
                            { value: "time", label: "Time" },
                            { value: "event", label: "Event code" },
                        ]}
                    />
                }
            />
            <div className="space-y-3 p-4 empty:hidden sm:p-5">
                {!query.isFetchNextPageError && (
                    <QueryStatus
                        query={query}
                        label="Loading security activity…"
                        source="Security activity"
                    />
                )}
                {query.isSuccess && events.length === 0 && (
                    <EmptyState
                        icon={ScrollText}
                        message={
                            category === "all"
                                ? "No recent security activity."
                                : "No matching security events."
                        }
                    />
                )}
            </div>
            <ScrollList
                label="Security activity"
                framed
                className="rounded-none border-0 bg-transparent"
                rows={events}
                getKey={(event) => event.id}
                continuation={listContinuation(query, "Loading more events…", "next")}
                renderItem={(event) => {
                    const code = event.event;
                    const title =
                        names.get(code) ??
                        code
                            .replaceAll("_", " ")
                            .replace(/^./, (letter) => letter.toUpperCase());
                    const Icon = eventIcon(code);
                    return (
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
                                icon={
                                    <Icon
                                        className={
                                            code.endsWith("_failed")
                                                ? "text-red-400"
                                                : "text-primary-400"
                                        }
                                    />
                                }
                                detail={
                                    <Timestamp
                                        value={event.createdAt}
                                        className="text-xs leading-5 text-primary-400"
                                    />
                                }
                            >
                                <span className="font-medium">
                                    <span className="sr-only">Event details for </span>
                                    {title}
                                </span>
                            </FeedRow>
                            <dl className="mx-3 mb-3 grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-2 rounded-lg bg-surface-empty p-3 text-xs wrap-anywhere text-primary-300 [&>dt]:text-primary-400">
                                <dt>Account</dt>
                                <dd>{event.account}</dd>
                                <dt>Event</dt>
                                <dd>
                                    <code>{code}</code>
                                </dd>
                                <dt>Event ID</dt>
                                <dd>
                                    <code>{event.id}</code>
                                </dd>
                            </dl>
                        </details>
                    );
                }}
            />
        </>
    );
}
