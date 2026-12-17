import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { formatMetric } from "@homelab/ui";
import { Cpu } from "lucide-react";

import { AgentLabel } from "./AgentLabel";
import type { WorkChoices } from "./useWorkChoices";

/** Show all three measurements for each contributor, ordered by the selected one.
 * @param props - The shared model directory, run totals and breakdown settings.
 * @returns Ranked groups with the measured share and missing coverage where relevant.
 */
export function UsageBreakdown({
    choices,
    history,
    group,
    metric,
}: {
    readonly choices: WorkChoices;
    readonly history: ToolContracts["mira_runs_usage"]["output"];
    readonly group: "agents" | "models";
    readonly metric: "runs" | "tokens" | "seconds";
}) {
    const total = history.totals[metric];
    const limited = group === "agents" ? history.moreAgents : history.moreModels;
    const groups = history[group].toSorted(
        (a, b) => (b.counts[metric] ?? -1) - (a.counts[metric] ?? -1)
    );
    return (
        <>
            {limited && (
                <p className="text-xs text-primary-400">
                    Showing the 50 groups with the most runs.
                </p>
            )}
            <ul className="divide-y divide-primary-700">
                {groups.map(({ name, provider, counts }) => {
                    const value = counts[metric];
                    const person =
                        group === "agents"
                            ? choices.agents.data?.find((a) => a.name === name)
                            : undefined;
                    const model =
                        group === "models"
                            ? choices.models.find(
                                  (m) => m.provider === provider && m.model === name
                              )
                            : undefined;
                    const source =
                        choices.catalog.data?.quotas.find((q) => q.provider === provider)
                            ?.name ?? provider;
                    const share = total && value !== null ? (value / total) * 100 : 0;
                    return (
                        <li
                            className="min-w-0 space-y-2 py-3 first:pt-0 last:pb-0"
                            key={JSON.stringify([provider, name])}
                        >
                            <div className="flex min-w-0 flex-wrap items-center justify-between gap-x-3 gap-y-1 text-sm font-medium">
                                <AgentLabel
                                    agent={
                                        group === "agents" && name === "Mira"
                                            ? "mira"
                                            : person
                                    }
                                    {...(group === "models" && { icon: Cpu })}
                                >
                                    {model?.displayName || name}
                                </AgentLabel>
                                {source && (
                                    <span className="min-w-0 text-xs wrap-anywhere text-primary-400">
                                        {source}
                                    </span>
                                )}
                            </div>
                            {total !== null && total > 0 && (
                                <div
                                    className="h-1 overflow-hidden rounded-full bg-primary-700"
                                    aria-hidden="true"
                                >
                                    <div
                                        className="h-full rounded-full bg-accent-400 motion-safe:transition-[width]"
                                        style={{ width: share + "%" }}
                                    />
                                </div>
                            )}
                            <div className="flex min-w-0 flex-wrap items-baseline gap-x-3 gap-y-1 text-xs text-primary-300 tabular-nums">
                                <span>
                                    {formatMetric(counts.runs)}{" "}
                                    {counts.runs === 1 ? "run" : "runs"}
                                </span>
                                <span>
                                    {counts.tokens === null
                                        ? "Tokens unavailable"
                                        : formatMetric(counts.tokens) + " tokens"}
                                </span>
                                <span>
                                    {counts.finished === 0
                                        ? "Time unavailable"
                                        : formatMetric(counts.seconds, "seconds")}
                                </span>
                            </div>
                            {counts.reported > 0 && counts.reported < counts.runs && (
                                <p className="text-xs text-amber-300">
                                    Tokens reported by {counts.reported} of {counts.runs}{" "}
                                    runs
                                </p>
                            )}
                        </li>
                    );
                })}
            </ul>
        </>
    );
}
