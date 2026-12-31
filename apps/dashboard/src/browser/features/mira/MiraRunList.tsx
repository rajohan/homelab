import type { MiraRunSummary } from "@homelab/contracts/mira";
import { Badge, type InfiniteScrollContinuation, ScrollList } from "@homelab/ui";
import { Bot } from "lucide-react";

import { DetailPanel } from "../../layout/DetailPanel";
import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { WorkDuration } from "../jobs/WorkDuration";
import { InventoryRow } from "../operations/InventoryRow";
import { MIRA, namedAgent } from "./agentAppearance";
import { AgentPicture } from "./AgentPicture";
import { AgentRunStatus } from "./AgentRunStatus";
import { useAgents } from "./useAgents";

function runSource(run: MiraRunSummary, automationsOnly: boolean) {
    if (run.automationName && run.automationName !== run.title) return run.automationName;
    if (automationsOnly) return null;
    if (run.automationId) return "Automation";
    return run.taskId || run.taskUnavailable ? "Task" : "Chat";
}

/**
 * Present agent runs with the same responsive list and scroll behavior as infrastructure jobs.
 * @returns Named conversations, actual outcomes and accessible actions in bounded history.
 */
export function MiraRunList({
    rows,
    embedded = false,
    automationsOnly = false,
    stale = false,
    continuation,
}: {
    readonly rows: readonly MiraRunSummary[];
    readonly embedded?: boolean;
    readonly automationsOnly?: boolean;
    readonly stale?: boolean;
    readonly continuation: InfiniteScrollContinuation;
}) {
    const profiles = useAgents(rows.some((run) => run.agent && run.agent !== MIRA.name));
    const [selected, setSelected] = useInspectorSelection<string>();
    return (
        <>
            <ScrollList
                label="Agent runs"
                triggerPrefix="agent-run"
                className={embedded ? "" : "rounded-none border-0 bg-transparent"}
                framed
                rows={rows}
                getKey={(run) => run.id}
                continuation={continuation}
                renderItem={(run) => {
                    const picture = namedAgent(run.agent, profiles.data);
                    const source = !embedded && runSource(run, automationsOnly);
                    return (
                        <InventoryRow
                            id={"agent-run-" + run.id}
                            title={run.title}
                            selected={selected === run.id}
                            onSelect={() => setSelected(run.id)}
                            icon={
                                picture ? (
                                    <AgentPicture agent={picture} />
                                ) : (
                                    <Bot className="text-primary-400" size={18} />
                                )
                            }
                            time={run.createdAt}
                            timeLabel="Submitted"
                            description={(!stale && run.currentStep) || run.message}
                            status={
                                stale &&
                                (run.state === "queued" || run.state === "running") ? (
                                    <Badge tone="warning">Stale</Badge>
                                ) : (
                                    <AgentRunStatus run={run} />
                                )
                            }
                        >
                            {run.agent && (
                                <span className="font-medium text-primary-200">
                                    {run.agent}
                                </span>
                            )}
                            {source && <span>{source}</span>}
                            <WorkDuration run={run} stale={stale} />
                        </InventoryRow>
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
