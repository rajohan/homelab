import type { MiraRun } from "@homelab/contracts/mira";
import { useInfiniteQuery, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { api } from "../../api/client";
import { ChatActivity } from "./ChatActivity";
import type { ChatDisplaySettings } from "./chatDisplay";

/** The newest activity, the conversation's latest run when it was read, and whether that
 * run was working. */
type Latest = Awaited<ReturnType<typeof api.mira.activity.query>> & {
    readonly run: string | undefined;
    readonly active: boolean;
};

function useActivity(
    conversationId: string,
    run: MiraRun | null | undefined,
    enabled: boolean,
    open: boolean
) {
    const client = useQueryClient();
    const active = run?.state === "queued" || run?.state === "running";
    // One cache for the whole conversation, so runs starting and ending keep what is shown.
    const queryKey = ["operations", "mira", "activity", conversationId];
    const latest = useQuery({
        queryKey,
        enabled,
        queryFn: async ({ signal }): Promise<Latest> => {
            const previous = client.getQueryData<Latest>(queryKey);
            const current = await api.mira.activity.query({ conversationId }, { signal });
            if (!previous?.rows.length) return { ...current, run: run?.id, active };
            const known = new Set(previous.rows.map((row) => row.id));
            // A worker can finish after its submitting turn and after newer
            // events moved the receipt off the first page.
            const waiting = previous.rows.find((row) => row.jobStatus === "waiting");
            const pages = [current];
            let page = current;
            while (
                page.nextCursor &&
                page.nextCursor !== previous.nextCursor &&
                (waiting
                    ? !page.rows.some((row) => row.id === waiting.id)
                    : !page.rows.some((row) => known.has(row.id)))
            ) {
                page = await api.mira.activity.query(
                    { conversationId, before: page.nextCursor },
                    { signal }
                );
                pages.unshift(page);
            }
            const refreshed = pages.flatMap((entry) => entry.rows);
            const freshIds = new Set(refreshed.map((row) => row.id));
            const rows = new Map(
                previous.rows
                    .filter((row) => row.jobStatus !== "waiting" || freshIds.has(row.id))
                    .map((row) => [row.id, row])
            );
            // Replace an existing receipt in place, even when it changed status.
            for (const row of refreshed) rows.set(row.id, row);
            return {
                ...current,
                run: run?.id,
                active,
                nextCursor: previous.nextCursor,
                rows: [...rows.values()],
            };
        },
        // Poll while a run works, then read once more for what it recorded after the last
        // read. A run can also start and end between two reads: one that ended since the
        // last successful read also reads once more.
        refetchInterval: (query) => {
            const data = query.state.data;
            if (active || data?.active) return 1000;
            if (run && data && data.run !== run.id && query.state.status === "success")
                return 1000;
            if (data?.rows.some((row) => row.jobStatus === "waiting")) return 5000;
            return open ? 10_000 : false;
        },
    });
    const history = useInfiniteQuery({
        queryKey: ["operations", "mira", "activity-history", conversationId],
        initialPageParam: undefined as string | undefined,
        enabled: false,
        queryFn: ({ pageParam, signal }) =>
            api.mira.activity.query(
                {
                    conversationId,
                    before: pageParam ?? latest.data?.nextCursor ?? undefined,
                },
                { signal }
            ),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
    });
    const rows = [
        ...new Map(
            [
                ...(history.data?.pages.toReversed().flatMap((page) => page.rows) ?? []),
                ...(latest.data?.rows ?? []),
            ].map((row) => [row.id, row])
        ).values(),
    ];
    return {
        rows,
        total: latest.data?.total ?? rows.length,
        continuation: {
            hasMore: history.data ? history.hasNextPage : !!latest.data?.nextCursor,
            loading: history.isFetching,
            error: history.error ?? latest.error ?? undefined,
            onLoadMore: () => {
                if (latest.isError) void latest.refetch();
                else if (history.isError) void history.refetch();
                else void history.fetchNextPage();
            },
        },
    };
}

/** Gather the activity of every run in the conversation, each agent's included, and load
 * the newest page separately from older ones so live polling stays bounded.
 * @returns The conversation's tools and provider work notes, with the latest run's status.
 */
export function LiveChatActivity({
    conversationId,
    run,
    display,
}: {
    readonly conversationId: string;
    /** The conversation's latest run, whose status shows while it works. */
    readonly run: MiraRun | null | undefined;
    readonly display: ChatDisplaySettings;
}) {
    const [open, setOpen] = useState(false);
    const activity = useActivity(conversationId, run, display.showActivity, open);
    return (
        <ChatActivity
            run={run ?? undefined}
            rows={activity.rows}
            display={display}
            total={activity.total}
            continuation={activity.continuation}
            onOpenChange={setOpen}
        />
    );
}
