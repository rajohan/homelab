import { ErrorNotice, InfiniteScrollTrigger, LoadingState, Markdown } from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Brain, Cpu } from "lucide-react";
import type { RefObject } from "react";

import { api } from "../../api/client";
import type { ChatDisplaySettings } from "./chatDisplay";
import { LiveChatActivity } from "./LiveChatActivity";

/** Inspect one expanded child thread in its owning conversation.
 * @returns Recorded activity, assignment and public message history.
 */
export function SubagentDetails({
    conversationId,
    agent,
    active,
    display,
    scroll,
}: {
    readonly conversationId: string;
    readonly scroll: RefObject<HTMLDivElement | null>;
    readonly agent: string;
    readonly active: boolean;
    readonly display: ChatDisplaySettings;
}) {
    type Page = Awaited<ReturnType<typeof api.mira.subagent.query>>;
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "subagent", conversationId, agent],
        initialPageParam: null as Page["nextCursor"],
        queryFn: ({ pageParam, signal }) =>
            api.mira.subagent.query(
                { id: conversationId, agent, ...(pageParam && { after: pageParam }) },
                { signal }
            ),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        refetchInterval: (current) =>
            active || current.state.data?.pages[0]?.state === "running" ? 1500 : false,
    });
    if (query.isError && !query.data) return <ErrorNotice error={query.error} />;
    const item = query.data?.pages[0];
    if (!item) return <LoadingState />;
    const messages = [
        ...new Map(
            query.data?.pages.flatMap((p) => p.messages).map((m) => [m.id, m])
        ).values(),
    ];
    if (item.assignment)
        messages.unshift({
            id: "assignment",
            role: "user",
            content: item.assignment,
            turn: "",
            position: 0,
        });
    if (item.reply && !query.hasNextPage)
        messages.push({
            id: "reply",
            role: "assistant",
            content: item.reply,
            turn: "",
            position: 0,
        });
    const effort =
        item.effort === "xhigh"
            ? "Extra high"
            : item.effort && item.effort.charAt(0).toUpperCase() + item.effort.slice(1);
    return (
        <article className="grid min-w-0 content-start gap-3">
            <dl className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-primary-300">
                <div className="inline-flex items-center gap-1.5">
                    <Cpu size={14} aria-hidden="true" />
                    <dt className="sr-only">Model</dt>
                    <dd>{item.model ?? "Model not reported"}</dd>
                </div>
                <div className="inline-flex items-center gap-1.5">
                    <Brain size={14} aria-hidden="true" />
                    <dt className="sr-only">Thinking</dt>
                    <dd>{effort ?? "Not reported"}</dd>
                </div>
            </dl>
            {messages.length > 0 ? (
                <ol aria-label="Messages" className="grid min-w-0 gap-3">
                    {messages.map((message) => (
                        <li key={message.id} className="grid min-w-0 gap-1">
                            <span className="text-xs font-semibold text-primary-300">
                                {message.role === "user" ? "Mira" : item.name}
                            </span>
                            <Markdown externalImages="ask">{message.content}</Markdown>
                        </li>
                    ))}
                </ol>
            ) : (
                <p className="text-sm text-primary-400">
                    {item.state === "running"
                        ? "Waiting for the first message…"
                        : "No messages were recorded."}
                </p>
            )}
            <InfiniteScrollTrigger
                rootRef={scroll}
                itemCount={messages.length}
                hasMore={query.hasNextPage}
                loading={query.isFetching}
                error={query.isFetchNextPageError ? query.error : undefined}
                onLoadMore={() => void query.fetchNextPage()}
            />
            {display.showActivity && (
                <LiveChatActivity
                    historicalRunId={item.runId}
                    agentThreadId={item.threadId}
                    agentActive={active && item.state === "running"}
                    display={display}
                />
            )}
        </article>
    );
}
