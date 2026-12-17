import { FeedRow, QueryStatus, readFailed, ScrollList, SectionPanel } from "@homelab/ui";
import { Bot, UserRound } from "lucide-react";

import { DetailPanel } from "../../layout/DetailPanel";
import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { MIRA, namedAgent } from "../mira/agentAppearance";
import { AgentPicture } from "../mira/AgentPicture";
import { AgentRunStatus } from "../mira/AgentRunStatus";
import { useAgents } from "../mira/useAgents";
import type { OverviewReadings } from "./useOverviewReadings";

/** Open the same live receipt view as Jobs, including for delegated and automated turns.
 * @param props - Active runs and whether the shared outage notice covers this feed.
 * @returns A bounded activity list while work is active, keeping any selected outcome open.
 */
export function AgentActivity({
    agents,
    disconnected,
}: Pick<OverviewReadings, "agents" | "disconnected">) {
    const { query, rows, continuation } = agents;
    const profiles = useAgents(
        !disconnected && rows.some((run) => run.agent && run.agent !== MIRA.name)
    );
    const [selected, setSelected] = useInspectorSelection<string>();
    return (
        <>
            {!disconnected && (readFailed(query) || rows.length > 0) && (
                <SectionPanel title="Agent activity" icon={Bot}>
                    {readFailed(query) && !query.isFetchNextPageError ? (
                        <QueryStatus query={query} label="Loading agent activity…" />
                    ) : (
                        <ScrollList
                            label="Queued and running agents"
                            className="overview-feed rounded-none"
                            itemClassName="border-t border-primary-700 pb-0 data-[index=0]:border-t-0"
                            bounded
                            rows={rows}
                            getKey={(run) => run.id}
                            continuation={continuation}
                            renderItem={(run) => {
                                const picture = namedAgent(run.agent, profiles.data);
                                return (
                                    <FeedRow
                                        render={(props) => (
                                            <button
                                                {...props}
                                                type="button"
                                                onClick={() => setSelected(run.id)}
                                            />
                                        )}
                                        icon={
                                            picture ? (
                                                <AgentPicture agent={picture} />
                                            ) : (
                                                <UserRound className="text-primary-400" />
                                            )
                                        }
                                        status={<AgentRunStatus run={run} />}
                                        detail={
                                            <span className="line-clamp-2 text-primary-300">
                                                {run.currentStep ||
                                                    run.automationName ||
                                                    run.title}
                                            </span>
                                        }
                                    >
                                        <span className="line-clamp-2">
                                            <strong>{run.agent ?? "Agent"}</strong>
                                            {run.currentStep && (
                                                <span className="font-normal text-primary-400">
                                                    {" "}
                                                    · {run.automationName || run.title}
                                                </span>
                                            )}
                                        </span>
                                    </FeedRow>
                                );
                            }}
                        />
                    )}
                </SectionPanel>
            )}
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
