import type { MiraMailDraft } from "@homelab/contracts/miraMail";
import {
    EmptyState,
    Inspector,
    listContinuation,
    OpenArrow,
    QueryStatus,
    ScrollList,
    Timestamp,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { History } from "lucide-react";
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
        getNextPageParam: (page, _pages, _last, params) =>
            page.nextCursor && !params.includes(page.nextCursor)
                ? page.nextCursor
                : undefined,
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
            {!query.isFetchNextPageError && (
                <QueryStatus query={query} label="Loading deliveries…" />
            )}
            {query.isSuccess && !query.hasNextPage && rows.length === 0 && (
                <EmptyState message="No deliveries recorded." />
            )}
            {(query.isSuccess || query.isFetchNextPageError) && (
                <ScrollList
                    label="Deliveries"
                    framed
                    rows={rows}
                    getKey={(row) => row.id}
                    continuation={listContinuation(
                        query,
                        "Loading older deliveries…",
                        "next"
                    )}
                    renderItem={(row) => (
                        <button
                            type="button"
                            onClick={() => select(row)}
                            className="group flex w-full items-center gap-2 p-3 text-left text-sm transition-colors hover:bg-white/5 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300"
                        >
                            <span className="min-w-0 flex-1 space-y-1">
                                <bdi className="block truncate font-medium">
                                    {row.content.subject}
                                </bdi>
                                <bdi className="block truncate text-primary-300">
                                    {row.content.to.join(", ")}
                                </bdi>
                                <Timestamp
                                    value={row.updatedAt}
                                    className="text-xs text-primary-400"
                                />
                            </span>
                            <ActionStatus state={row.state} />
                            <OpenArrow className="text-primary-400 group-hover:text-accent-300" />
                        </button>
                    )}
                />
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
