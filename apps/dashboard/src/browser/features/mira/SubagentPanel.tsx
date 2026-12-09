import { Disclosure, DisclosureButton, DisclosurePanel } from "@headlessui/react";
import {
    Badge,
    EmptyState,
    ErrorNotice,
    InfiniteScrollTrigger,
    LoadingState,
} from "@homelab/ui";
import { Bot, ChevronDown } from "lucide-react";
import { useRef } from "react";

import { AssignmentList } from "./AssignmentList";
import type { ChatDisplaySettings } from "./chatDisplay";
import { SubagentDetails } from "./SubagentDetails";
import { useSubagentTabs } from "./useSubagentTabs";

const stateTones = {
    completed: "positive",
    failed: "danger",
    interrupted: "warning",
} as const;

/** Show delegated threads together, fetching commands and output only for expanded rows.
 * @returns An expandable list in the workspace's Subagents tab.
 */
export function SubagentPanel({
    conversationId,
    active,
    display,
    runId,
}: {
    readonly conversationId: string;
    readonly active: boolean;
    readonly display: ChatDisplaySettings;
    readonly runId: string | undefined;
}) {
    const query = useSubagentTabs(conversationId, runId, active);
    const scroll = useRef<HTMLDivElement>(null);
    return (
        <div ref={scroll} className="min-h-0 flex-1 overflow-y-auto p-3 sm:p-4">
            <AssignmentList conversationId={conversationId} active={active} />
            {query.isPending && <LoadingState label="Loading subagents…" />}
            {query.error && !query.failedNextPage && <ErrorNotice error={query.error} />}
            {!query.isPending && !query.error && query.agents.length === 0 && (
                <EmptyState message="No subagents in this conversation yet." />
            )}
            {query.agents.length > 0 && (
                <ul
                    aria-label="Subagents in this conversation"
                    className="divide-y divide-primary-700 overflow-hidden rounded-lg border border-primary-700 bg-surface-card"
                >
                    {query.agents.map((agent) => (
                        <Disclosure key={agent.id} as="li">
                            <DisclosureButton className="group flex w-full cursor-pointer items-center gap-2.5 p-3 text-left hover:bg-primary-800 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300">
                                <Bot
                                    size={16}
                                    aria-hidden="true"
                                    className="shrink-0 text-accent-300"
                                />
                                <span className="min-w-0 flex-1 text-sm font-semibold wrap-anywhere text-primary-100">
                                    {agent.name}
                                </span>
                                <Badge
                                    tone={
                                        Object.hasOwn(stateTones, agent.state)
                                            ? stateTones[
                                                  agent.state as keyof typeof stateTones
                                              ]
                                            : "neutral"
                                    }
                                >
                                    {agent.state === "ended"
                                        ? "Run ended"
                                        : agent.state.charAt(0).toUpperCase() +
                                          agent.state.slice(1)}
                                </Badge>
                                <ChevronDown
                                    size={15}
                                    aria-hidden="true"
                                    className="shrink-0 text-primary-400 group-data-open:rotate-180"
                                />
                            </DisclosureButton>
                            <DisclosurePanel className="border-t border-primary-700 bg-surface-panel px-4 py-3">
                                <SubagentDetails
                                    scroll={scroll}
                                    conversationId={conversationId}
                                    agent={agent.id}
                                    active={active}
                                    display={display}
                                />
                            </DisclosurePanel>
                        </Disclosure>
                    ))}
                </ul>
            )}
            <InfiniteScrollTrigger
                rootRef={scroll}
                itemCount={query.agents.length}
                hasMore={query.hasNextPage}
                loading={query.isFetching}
                error={query.failedNextPage ? query.error : undefined}
                onLoadMore={() => void query.fetchNextPage()}
            />
        </div>
    );
}
