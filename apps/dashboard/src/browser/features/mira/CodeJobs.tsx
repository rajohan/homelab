import {
    Badge,
    EmptyState,
    HistoryEntry,
    LoadingState,
    ScrollList,
    SectionPanel,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Eye, Server, Terminal } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { ActionReview } from "./ActionReview";
import { codeJobCleanupDescriptions, codeJobLabels } from "./codeJobPresentation";
import { miraStatusTone } from "./statusTone";

/** Show commands and results from Main in Jobs.
 * @returns Owner-scoped history with review and cancellation actions.
 */
export function CodeJobs() {
    const [selected, setSelected] = useState<string>();
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "code_jobs"],
        initialPageParam: undefined as string | undefined,
        queryFn: ({ pageParam }) =>
            api.mira.codeJobs.list.query(pageParam ? { before: pageParam } : {}),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        refetchInterval: 5000,
    });
    const rows = query.data?.pages.flatMap((page) => page.rows) ?? [];
    return (
        <SectionPanel title="Code jobs" icon={Terminal}>
            {query.isPending && <LoadingState label="Loading code jobs…" />}
            {!query.isPending && !query.error && rows.length === 0 && (
                <EmptyState message="No code jobs yet." />
            )}
            <ScrollList
                label="Code job history"
                rows={rows}
                getKey={(job) => job.id}
                framed
                renderItem={(job) => (
                    <HistoryEntry
                        title={job.content.title}
                        icon={Server}
                        badge={
                            <Badge tone={miraStatusTone(job.state)}>
                                {codeJobLabels[job.state]}
                            </Badge>
                        }
                        showSingleActionInline
                        actions={[
                            {
                                id: "details",
                                label: job.state === "draft" ? "Review" : "View job",
                                icon: Eye,
                                onSelect: () => setSelected(job.id),
                            },
                        ]}
                    >
                        <p className="text-primary-400">
                            Main · {codeJobCleanupDescriptions[job.cleanup]}
                        </p>
                        {job.message && (
                            <p className="wrap-anywhere text-primary-300">
                                {job.message}
                            </p>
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
            {selected && (
                <ActionReview
                    action={{ kind: "job", id: selected }}
                    onClose={() => setSelected(undefined)}
                />
            )}
        </SectionPanel>
    );
}
