import { ErrorNotice, ScrollList, SectionPanel } from "@homelab/ui";
import { Bot, ChevronRight } from "lucide-react";
import { useState } from "react";

import { AgentRunStatus } from "../mira/AgentRunStatus";
import { MiraRunDetails } from "../mira/MiraRunDetails";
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
    const [selected, setSelected] = useState<string>();
    return (
        <>
            {!disconnected && (query.isError || rows.length > 0) && (
                <SectionPanel title="Agent activity" icon={Bot}>
                    {query.isError && !query.isFetchNextPageError ? (
                        <ErrorNotice error={query.error} />
                    ) : (
                        <ScrollList
                            label="Queued and running agents"
                            className="max-h-[min(15rem,40dvh)]"
                            bounded
                            framed
                            rows={rows}
                            getKey={(run) => run.id}
                            continuation={continuation}
                            renderItem={(run) => (
                                <button
                                    type="button"
                                    onClick={() => setSelected(run.id)}
                                    className="flex min-h-12 w-full items-center gap-2 rounded-md p-3 text-left text-sm hover:bg-primary-800 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300"
                                >
                                    <span className="min-w-0 flex-1 wrap-anywhere">
                                        <strong>{run.agent ?? "Agent"}</strong>
                                        <span className="block text-primary-300">
                                            {run.automationName || run.title}
                                        </span>
                                    </span>
                                    <AgentRunStatus run={run} />
                                    <ChevronRight
                                        size={16}
                                        className="shrink-0 text-primary-400"
                                        aria-hidden="true"
                                    />
                                </button>
                            )}
                        />
                    )}
                </SectionPanel>
            )}
            {selected && (
                <MiraRunDetails id={selected} onClose={() => setSelected(undefined)} />
            )}
        </>
    );
}
