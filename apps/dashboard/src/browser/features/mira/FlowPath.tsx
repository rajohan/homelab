import type { MiraAgent, MiraFlow } from "@homelab/contracts/mira";
import { ArrowRight, ShieldCheck, UserRound } from "lucide-react";

import { AgentPicture } from "./AgentPicture";

/** Preview a flow in reading order without revealing its individual briefs.
 * @param props - Saved or draft steps and the current specialist directory.
 * @returns A wrapping sequence with a shield for read-only reviews.
 */
export function FlowPath({
    steps,
    agents,
}: {
    readonly steps: readonly MiraFlow["steps"][number][];
    readonly agents: readonly MiraAgent[];
}) {
    return (
        <ol
            className="@container/flow flex min-w-0 flex-wrap items-center gap-x-1.5 gap-y-2 text-xs"
            aria-label="Flow order"
        >
            {steps.map(({ agentId, kind }, index) => {
                const agent = agents.find((item) => item.id === agentId);
                const review = kind === "review";
                return (
                    <li
                        key={index}
                        className="inline-flex max-w-full min-w-0 items-center gap-1.5 @max-[19rem]/flow:gap-1"
                    >
                        {index > 0 && (
                            <ArrowRight
                                aria-hidden="true"
                                size={13}
                                className="shrink-0 text-primary-400"
                            />
                        )}
                        <span className="inline-flex min-w-0 items-center gap-1.5 rounded-lg border border-white/7 bg-white/4 py-1 ps-1 pe-2 text-primary-100 @max-[19rem]/flow:gap-1 @max-[19rem]/flow:pe-1.5">
                            {agent ? (
                                <AgentPicture agent={agent} />
                            ) : (
                                <UserRound aria-hidden="true" size={15} />
                            )}
                            <span className="min-w-0 wrap-anywhere">
                                <span className="sr-only">
                                    {review ? "Review by " : "Work by "}
                                </span>
                                {agent?.name ?? "Unavailable"}
                            </span>
                            {review && (
                                <ShieldCheck
                                    aria-hidden="true"
                                    className="shrink-0 text-accent-300"
                                    size={14}
                                />
                            )}
                        </span>
                    </li>
                );
            })}
        </ol>
    );
}
