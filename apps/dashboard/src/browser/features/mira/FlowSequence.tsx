import type { MiraAgent, MiraFlow } from "@homelab/contracts/mira";
import { Badge, OpenArrow } from "@homelab/ui";
import { ShieldCheck, UserRound, Wrench } from "lucide-react";

import { AgentPicture } from "./AgentPicture";

/** Trace the saved work and review order. Review steps are always read-only.
 * @param props - Steps, current directory and a way to inspect the selected specialist.
 * @returns The configured handoffs and provider preferences, without any simulated run state.
 */
export function FlowSequence({
    steps,
    agents,
    onAgent,
}: {
    readonly steps: MiraFlow["steps"];
    readonly agents: readonly MiraAgent[];
    readonly onAgent: (agent: MiraAgent) => void;
}) {
    return (
        <ol aria-label="Flow order" className="grid min-w-0 grid-cols-1">
            {steps.map((step, index) => {
                const agent = agents.find((a) => a.id === step.agentId);
                const review = step.kind === "review";
                const Mark = review ? ShieldCheck : Wrench;
                return (
                    <li
                        key={index}
                        className="relative min-w-0 not-last:pb-2 not-last:before:absolute not-last:before:inset-s-4.5 not-last:before:top-8 not-last:before:-bottom-1 not-last:before:w-px not-last:before:bg-primary-600"
                    >
                        <button
                            type="button"
                            className="group/visit relative flex w-full min-w-0 items-start gap-2.5 rounded-lg p-1 text-start transition-colors focus-visible:outline-2 focus-visible:outline-accent-300 enabled:cursor-pointer hover:enabled:bg-white/6 motion-reduce:transition-none"
                            disabled={!agent}
                            aria-label={
                                agent
                                    ? `Open ${agent.name} from step ${index + 1}, ${review ? "review" : "work"}`
                                    : undefined
                            }
                            onClick={() => {
                                if (agent) onAgent(agent);
                            }}
                        >
                            {agent ? (
                                <AgentPicture size="md" agent={agent} />
                            ) : (
                                <UserRound
                                    aria-hidden="true"
                                    className="size-7 text-primary-400"
                                />
                            )}
                            <span className="min-w-0 flex-1">
                                <span className="flex min-h-7 min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                                    <span className="text-sm font-medium wrap-anywhere text-primary-100">
                                        {agent?.name ?? "Unavailable"}
                                    </span>
                                    <Badge tone={review ? "info" : "neutral"}>
                                        <Mark
                                            size={12}
                                            className="me-1 shrink-0"
                                            aria-hidden="true"
                                        />
                                        {review ? "Review" : "Work"}
                                    </Badge>
                                </span>
                                {review && (
                                    <span className="block text-xs leading-5 text-primary-400">
                                        Read only
                                        {step.preferOther &&
                                            " · Prefers another provider"}
                                    </span>
                                )}
                            </span>
                            {agent && (
                                <OpenArrow className="mt-1.5 shrink-0 text-primary-400 opacity-0 group-hover/visit:opacity-100 group-focus-visible/visit:opacity-100 motion-safe:transition-opacity" />
                            )}
                        </button>
                    </li>
                );
            })}
        </ol>
    );
}
