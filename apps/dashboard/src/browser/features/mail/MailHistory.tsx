import type { MiraMailDraft } from "@homelab/contracts/miraMail";
import { Button, EmptyState, formatDateTime, Inspector, QueryStatus } from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { ChevronDown, History } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { ActionStatus } from "../mira/ActionStatus";
import { MailReview } from "../mira/MailReview";

/** Show local delivery receipts, including queued or uncertain sends that have no sent copy yet.
 * @returns The operator's delivery history and existing version-checked review actions.
 */
export function MailHistory({ onClose }: { readonly onClose: () => void }) {
    const [selected, select] = useState<MiraMailDraft>();
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "mail", "history"],
        gcTime: 0,
        initialPageParam: undefined as string | undefined,
        queryFn: ({ pageParam, signal }) =>
            api.mira.mail.deliveries.query({ before: pageParam }, { signal }),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        refetchInterval: (state) =>
            state.state.data?.pages.some((p) =>
                p.rows.some((row) => row.state === "queued" || row.state === "sending")
            )
                ? 5000
                : 30_000,
    });
    const rows = query.data?.pages.flatMap((page) => page.rows) ?? [];
    const current = rows.find((r) => r.id === selected?.id);
    return (
        <Inspector
            title="Delivery history"
            icon={History}
            returnTo="Mail"
            onClose={onClose}
        >
            <QueryStatus query={query} label="Loading deliveries…" />
            {query.isSuccess && rows.length === 0 && (
                <EmptyState message="No deliveries recorded." />
            )}
            {query.isSuccess && (
                <ul className="divide-y divide-primary-700">
                    {rows.map((row) => (
                        <li key={row.id}>
                            <button
                                type="button"
                                className="flex w-full items-start gap-2 py-3 text-left text-sm hover:text-accent-300"
                                onClick={() => select(row)}
                            >
                                <span className="min-w-0 flex-1 space-y-1">
                                    <bdi className="block truncate font-medium">
                                        {row.content.subject}
                                    </bdi>
                                    <bdi className="block truncate text-primary-300">
                                        {row.content.to.join(", ")}
                                    </bdi>
                                    <time
                                        className="block text-xs text-primary-400"
                                        dateTime={row.updatedAt}
                                    >
                                        {formatDateTime(row.updatedAt)}
                                    </time>
                                </span>
                                <ActionStatus state={row.state} />
                            </button>
                        </li>
                    ))}
                </ul>
            )}
            {query.hasNextPage && (
                <Button
                    variant="secondary"
                    busy={query.isFetchingNextPage}
                    icon={ChevronDown}
                    onClick={() => void query.fetchNextPage()}
                >
                    Load more
                </Button>
            )}
            {current && (
                <MailReview
                    draft={current}
                    current={query}
                    onClose={() => select(undefined)}
                />
            )}
        </Inspector>
    );
}
