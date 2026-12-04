import type { MiraCodeJob } from "@homelab/contracts/miraCodeJobs";
import {
    Badge,
    Card,
    HistoryEntry,
    LoadingState,
    Modal,
    ScrollList,
    SectionHeader,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Eye, Server, Terminal } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { CodeJobDetails } from "./CodeJobDetails";
import { codeJobCleanupDescriptions, codeJobTones } from "./codeJobPresentation";

/**
 * Show durable code work in Jobs or an owned conversation.
 * @returns Shared bounded history and explicit draft/review actions.
 */
export function CodeJobs({
    onClose,
    conversationId,
}: {
    readonly onClose?: () => void;
    readonly conversationId?: string | undefined;
}) {
    const [selected, setSelected] = useState<MiraCodeJob>();
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "code_jobs", conversationId],
        initialPageParam: undefined as string | undefined,
        queryFn: ({ pageParam }) =>
            api.mira.codeJobs.list.query({
                ...(conversationId ? { conversationId } : {}),
                ...(pageParam ? { before: pageParam } : {}),
            }),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        refetchInterval: 5000,
    });
    const rows = query.data?.pages.flatMap((page) => page.rows) ?? [];
    const content = (
        <div className="space-y-4">
            <SectionHeader
                title={onClose ? "Commands and results" : "Code jobs"}
                icon={Terminal}
                description="Commands, logs and results from Main."
            />
            {query.isPending && <LoadingState label="Loading code jobs…" />}
            {!query.isPending && !query.error && rows.length === 0 && (
                <p className="text-sm text-primary-400">
                    No code jobs yet. Ask Mira to prepare a command in Chat.
                </p>
            )}
            <ScrollList
                label="Code job history"
                rows={rows}
                getKey={(job) => job.id}
                framed
                className="max-h-128"
                renderItem={(job) => (
                    <HistoryEntry
                        title={job.content.title}
                        icon={Server}
                        badge={
                            <Badge tone={codeJobTones[job.state]}>
                                {job.state.replaceAll("_", " ")}
                            </Badge>
                        }
                        showSingleActionInline
                        actions={[
                            {
                                id: "details",
                                label: job.state === "draft" ? "Review" : "View job",
                                icon: Eye,
                                onSelect: () => setSelected(job),
                            },
                        ]}
                    >
                        <p className="text-primary-400">
                            Main · {codeJobCleanupDescriptions[job.cleanup]}
                        </p>
                        {job.message && <p className="text-primary-300">{job.message}</p>}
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
                <CodeJobDetails job={selected} onClose={() => setSelected(undefined)} />
            )}
        </div>
    );
    return onClose ? (
        <Modal title="Code jobs" onClose={onClose} size="wide">
            {content}
        </Modal>
    ) : (
        <Card>{content}</Card>
    );
}
