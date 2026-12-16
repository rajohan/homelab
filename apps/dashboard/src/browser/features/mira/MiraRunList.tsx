import type { MiraRunSummary } from "@homelab/contracts/mira";
import type { TableSort } from "@homelab/contracts/tableSort";
import {
    FeedRow,
    type InfiniteScrollContinuation,
    SortedList,
    Timestamp,
} from "@homelab/ui";
import { Bot } from "lucide-react";

import { DetailPanel } from "../../layout/DetailPanel";
import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { MIRA, namedAgent } from "./agentAppearance";
import { AgentPicture } from "./AgentPicture";
import { AgentRunStatus } from "./AgentRunStatus";
import { useAgents } from "./useAgents";

function runSource(run: MiraRunSummary) {
    if (run.automationName && run.automationName !== run.title) return run.automationName;
    if (run.automationId) return "Automation";
    return run.taskId ? "Task" : "Chat";
}

/**
 * Present agent runs with the same responsive list and scroll behavior as infrastructure jobs.
 * @returns Named conversations, actual outcomes and accessible actions in bounded history.
 */
export function MiraRunList({
    rows,
    embedded = false,
    continuation,
    sort,
    onSortChange,
}: {
    readonly rows: readonly MiraRunSummary[];
    readonly embedded?: boolean;
    readonly continuation: InfiniteScrollContinuation;
    readonly sort?: TableSort | null;
    readonly onSortChange?: (sort: TableSort | null) => void;
}) {
    const profiles = useAgents(rows.some((run) => run.agent && run.agent !== MIRA.name));
    const [selected, setSelected] = useInspectorSelection<string>();
    return (
        <>
            <SortedList
                label="Agent runs"
                triggerPrefix="agent-run"
                framed
                rows={rows}
                getKey={(run) => run.id}
                continuation={continuation}
                {...(onSortChange ? { sort: sort ?? null, onSortChange } : {})}
                fields={[
                    { value: "conversation", label: "Conversation" },
                    { value: "state", label: "Status" },
                    { value: "time", label: "Queued" },
                ]}
                renderItem={(run) => {
                    const picture = namedAgent(run.agent, profiles.data);
                    return (
                        <FeedRow
                            render={(props) => (
                                <button
                                    {...props}
                                    type="button"
                                    id={"agent-run-" + run.id}
                                    onClick={() => setSelected(run.id)}
                                />
                            )}
                            icon={
                                picture ? (
                                    <AgentPicture agent={picture} />
                                ) : (
                                    <Bot className="text-primary-400" />
                                )
                            }
                            status={<AgentRunStatus run={run} />}
                            detail={
                                <span className="mt-0.5 grid gap-1 text-xs leading-5 text-primary-400">
                                    <span className="flex flex-wrap items-center gap-x-3">
                                        {run.agent && (
                                            <span className="font-medium text-primary-200">
                                                {run.agent}
                                            </span>
                                        )}
                                        {!embedded && <span>{runSource(run)}</span>}
                                        <span className="sr-only">Queued </span>
                                        <Timestamp value={run.createdAt} />
                                    </span>
                                    {run.message && (
                                        <span className="line-clamp-2 text-primary-300">
                                            {run.message}
                                        </span>
                                    )}
                                </span>
                            }
                        >
                            <span className="font-medium">
                                <span className="sr-only">Open details for </span>
                                {run.title}
                            </span>
                        </FeedRow>
                    );
                }}
            />
            {selected && (
                <DetailPanel
                    key={selected}
                    initial={{ kind: "agent", id: selected }}
                    onClose={() => setSelected(undefined)}
                />
            )}
        </>
    );
}
