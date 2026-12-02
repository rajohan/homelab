import type { MiraRun } from "@homelab/contracts/mira";
import { useInfiniteQuery, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { api } from "../../api/client";
import { ChatActivity } from "./ChatActivity";
import type { ChatDisplaySettings } from "./chatDisplay";

function useActivity(
    id: string,
    active: boolean,
    enabled: boolean,
    open: boolean,
    agentThreadId?: string
) {
    const kind = agentThreadId ? "tools" : "timeline";
    const client = useQueryClient();
    const queryKey = ["operations", "mira", "activity", id, kind, active, agentThreadId];
    const interval = active ? 1000 : 10_000;
    const latest = useQuery({
        queryKey,
        enabled,
        queryFn: async ({ signal }) => {
            type Page = Awaited<ReturnType<typeof api.mira.activity.query>>;
            const previous = client.getQueryData<Page>(queryKey);
            const current = await api.mira.activity.query(
                { id, kind, agentThreadId },
                { signal }
            );
            if (!previous?.rows.length) return current;
            const known = new Set(previous.rows.map((row) => row.id));
            const pages = [current];
            let page = current;
            while (page.nextCursor && !page.rows.some((row) => known.has(row.id))) {
                page = await api.mira.activity.query(
                    { id, kind, agentThreadId, before: page.nextCursor },
                    { signal }
                );
                pages.unshift(page);
            }
            return {
                ...current,
                nextCursor: previous.nextCursor,
                rows: [
                    ...new Map(
                        [...previous.rows, ...pages.flatMap((entry) => entry.rows)].map(
                            (row) => [row.id, row]
                        )
                    ).values(),
                ],
            };
        },
        refetchInterval: active || open ? interval : false,
    });
    const history = useInfiniteQuery({
        queryKey: ["operations", "mira", "activity-history", id, kind, agentThreadId],
        initialPageParam: undefined as string | undefined,
        enabled: false,
        queryFn: ({ pageParam, signal }) =>
            api.mira.activity.query(
                {
                    id,
                    kind,
                    agentThreadId,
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

/** Load newest activity separately from older pages so live polling stays bounded.
 * @returns Current tools and provider work notes using the shared chat presentation.
 */
export function LiveChatActivity({
    run,
    display,
    historicalRunId,
    agentThreadId,
    agentActive,
}:
    | {
          readonly run: MiraRun;
          readonly historicalRunId?: never;
          readonly agentThreadId?: never;
          readonly agentActive?: never;
          readonly display: ChatDisplaySettings;
      }
    | {
          readonly run?: never;
          readonly historicalRunId: string;
          readonly agentThreadId?: string;
          readonly agentActive?: boolean;
          readonly display: ChatDisplaySettings;
      }) {
    const [open, setOpen] = useState(false);
    const active =
        agentActive === true || run?.state === "queued" || run?.state === "running";
    const activity = useActivity(
        historicalRunId ?? run.id,
        active,
        display.showActivity && (!historicalRunId || open || Boolean(agentThreadId)),
        open,
        agentThreadId
    );
    return (
        <ChatActivity
            run={run}
            runId={historicalRunId ?? run.id}
            rows={activity.rows}
            display={display}
            total={activity.total}
            continuation={activity.continuation}
            onOpenChange={setOpen}
        />
    );
}
