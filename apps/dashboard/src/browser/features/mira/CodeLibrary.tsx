import type { MiraCodePublication } from "@homelab/contracts/miraCode";
import {
    Badge,
    ConfirmDialog,
    EmptyState,
    formatDateTime,
    HistoryEntry,
    LoadingState,
    ScrollList,
    SectionPanel,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Eye, GitPullRequest, Trash2 } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { ActionReview } from "./ActionReview";
import { miraStatusTone } from "./statusTone";

/** Show publication drafts and delivery outcomes in Jobs.
 * @returns Owner-scoped history with review and cancellation actions.
 */
export function CodeLibrary() {
    const [reviewing, setReviewing] = useState<string>();
    const [cancelling, setCancelling] = useState<MiraCodePublication>();
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "code"],
        initialPageParam: undefined as string | undefined,
        queryFn: ({ pageParam }) =>
            api.mira.code.list.query(pageParam ? { before: pageParam } : {}),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        refetchInterval: 5000,
    });
    const cancel = useOperation((draft: MiraCodePublication) =>
        api.mira.code.cancel.mutate({ id: draft.id, version: draft.version })
    );
    const rows = query.data?.pages.flatMap((page) => page.rows) ?? [];
    return (
        <SectionPanel title="Code changes" icon={GitPullRequest}>
            {query.isPending && <LoadingState label="Loading code proposals…" />}
            {!query.isPending && !query.error && rows.length === 0 && (
                <EmptyState message="No code changes yet." />
            )}
            <ScrollList
                label="Code change history"
                rows={rows}
                getKey={(draft) => draft.id}
                framed
                renderItem={(draft) => (
                    <HistoryEntry
                        title={draft.content.title}
                        icon={GitPullRequest}
                        badge={
                            <Badge tone={miraStatusTone(draft.state)}>
                                {draft.state.replaceAll("_", " ")}
                            </Badge>
                        }
                        actions={[
                            {
                                id: "review",
                                label:
                                    draft.state === "draft"
                                        ? "Review and create PR"
                                        : "View proposal",
                                icon: Eye,
                                onSelect: () => setReviewing(draft.id),
                            },
                            ...(["draft", "queued"].includes(draft.state)
                                ? [
                                      {
                                          id: "cancel",
                                          label: "Cancel proposal",
                                          icon: Trash2,
                                          danger: true,
                                          onSelect: () => setCancelling(draft),
                                      },
                                  ]
                                : []),
                        ]}
                    >
                        <p>Base {draft.content.commit.slice(0, 12)} · rajohan/homelab</p>
                        <time
                            className="block text-xs text-primary-400"
                            dateTime={draft.updatedAt}
                        >
                            {formatDateTime(draft.updatedAt)}
                        </time>
                        {draft.message && (
                            <p className="text-primary-300">{draft.message}</p>
                        )}
                    </HistoryEntry>
                )}
                continuation={{
                    hasMore: query.hasNextPage,
                    loading: query.isFetchingNextPage,
                    refreshing: query.isRefetching,
                    error: query.isError ? query.error : undefined,
                    onLoadMore: () =>
                        void (query.isRefetchError
                            ? query.refetch()
                            : query.fetchNextPage()),
                }}
            />
            {reviewing && (
                <ActionReview
                    action={{ kind: "code", id: reviewing }}
                    onClose={() => setReviewing(undefined)}
                />
            )}
            {cancelling && (
                <ConfirmDialog
                    title="Cancel proposal"
                    description="Cancel this draft or queued proposal. An attempted publication can only be inspected."
                    confirmLabel="Cancel proposal"
                    onClose={() => setCancelling(undefined)}
                    onConfirm={async () => {
                        await cancel.mutateAsync(cancelling);
                        setCancelling(undefined);
                    }}
                />
            )}
        </SectionPanel>
    );
}
