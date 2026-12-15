import type { MiraRun } from "@homelab/contracts/mira";
import { listContinuation } from "@homelab/ui";
import {
    type InfiniteData,
    useInfiniteQuery,
    useQueryClient,
} from "@tanstack/react-query";

import { api } from "../../api/client";
import { ChatActivity } from "./ChatActivity";
import type { ChatDisplaySettings } from "./chatDisplay";
import type { WorkPanels, WorkSteps } from "./ChatWork";

type Page = Awaited<ReturnType<typeof api.mira.activity.query>>;
type Row = Page["rows"][number];
type ActivityPage = Page & {
    readonly run: string | undefined;
    readonly active: boolean;
};

function pending(row: Row) {
    return (
        row.kind === "tool" &&
        (row.jobStatus === "waiting" ||
            row.state === "running" ||
            row.state === "awaiting_approval")
    );
}

// A failed refresh leaves the log readable, but no cached receipt proves a tool is still running.
function lastKnown(row: Row): Row {
    if (row.jobStatus === "waiting") return { ...row, jobStatus: "unavailable" };
    return pending(row) ? { ...row, state: "unknown" } : row;
}

// Keep the boundary with manually loaded history fixed. Read through a burst of
// new events until it overlaps the last view, without importing older rows.
async function refreshLatest(previous: Page, read: (before?: string) => Promise<Page>) {
    const current = await read();
    if (previous.rows.length === 0 || current.total < previous.rows.length)
        return current;
    const known = new Set(previous.rows.map((row) => row.id));
    const pages = [current];
    let page = current;
    while (page.nextCursor && !page.rows.some((row) => known.has(row.id))) {
        page = await read(page.nextCursor);
        pages.unshift(page);
    }
    const fresh = pages.flatMap((part) => part.rows);
    const overlap = fresh.findIndex((row) => known.has(row.id));
    if (overlap === -1) return { ...current, nextCursor: page.nextCursor, rows: fresh };
    const first = fresh[overlap];
    const start = previous.rows.findIndex((row) => row.id === first?.id);
    const prefix = previous.rows.slice(0, start);

    // A pending tool can be far behind the live edge. Jump to the event
    // immediately after it instead of rereading every intervening page.
    // Only notes split into subrows, so a tool's successor starts an event.
    const updated = new Map<string, Row>();
    for (let i = prefix.length - 1; i >= 0; i--) {
        const row = prefix[i];
        const next = previous.rows[i + 1];
        if (!row || !next || !pending(row) || updated.has(row.id)) continue;
        const older = await read(next.id);
        for (const entry of older.rows) updated.set(entry.id, entry);
    }
    return {
        ...current,
        nextCursor: previous.nextCursor,
        rows: [
            ...prefix.map((row) => updated.get(row.id) ?? row),
            ...fresh.slice(overlap),
        ],
    };
}

function useActivity(
    conversationId: string,
    run: MiraRun | null | undefined,
    enabled: boolean,
    open: boolean
) {
    const client = useQueryClient();
    const active = run?.state === "queued" || run?.state === "running";
    const queryKey = ["operations", "mira", "activity", conversationId, open];
    const activity = useInfiniteQuery({
        queryKey,
        enabled,
        initialPageParam: null as string | null,
        queryFn: async ({ pageParam, signal }): Promise<ActivityPage> => {
            const data = client.getQueryData<InfiniteData<ActivityPage>>(queryKey);
            const previous = data?.pages[data.pageParams.indexOf(pageParam)];
            const read = (before?: string) =>
                api.mira.activity.query({ conversationId, before }, { signal });
            if (pageParam && previous && !previous.rows.some(pending)) return previous;
            const page =
                open && pageParam === null && previous
                    ? await refreshLatest(previous, read)
                    : await read(pageParam ?? undefined);
            return { ...page, run: run?.id, active };
        },
        getNextPageParam: (page) => page.nextCursor,
        placeholderData: (previous, query) =>
            query?.queryKey[3] === conversationId ? previous : undefined,
        // Read once more when the latest run ends or a whole run elapsed between reads.
        refetchInterval: (query) => {
            const pages = query.state.data?.pages;
            const latest = pages?.[0];
            if (active || latest?.active || latest?.working) return 1000;
            if (
                run &&
                latest &&
                latest.run !== run.id &&
                query.state.status === "success"
            )
                return 1000;
            if (pages?.some((page) => page.rows.some(pending))) return 5000;
            return open ? 10_000 : false;
        },
    });
    const rows = enabled
        ? (activity.data?.pages.toReversed().flatMap((page) => page.rows) ?? [])
        : [];
    // A failed request for older entries does not invalidate the latest page.
    const stale = activity.isRefetchError;
    return {
        rows: stale ? rows.map((row) => lastKnown(row)) : rows,
        working: enabled && !stale && !!activity.data?.pages[0]?.working,
        total: enabled ? (activity.data?.pages[0]?.total ?? rows.length) : 0,
        continuation: listContinuation(activity, "Loading earlier activity…"),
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
    panels,
    steps,
}: {
    readonly conversationId: string;
    /** The conversation's latest run, whose status shows while it works. */
    readonly run: MiraRun | null | undefined;
    readonly display: ChatDisplaySettings;
    readonly panels: WorkPanels;
    readonly steps: WorkSteps;
}) {
    const open = panels.panel === "activity";
    const activity = useActivity(conversationId, run, display.showActivity, open);
    return (
        <ChatActivity
            run={run ?? undefined}
            rows={activity.rows}
            display={display}
            total={activity.total}
            working={activity.working}
            continuation={activity.continuation}
            panels={panels}
            steps={steps}
        />
    );
}
