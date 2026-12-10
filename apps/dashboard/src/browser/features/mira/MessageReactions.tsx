import type { MiraMessage } from "@homelab/contracts/mira";

import { MIRA } from "./agentAppearance";
import { AgentFaces } from "./AgentFaces";
import { useAgents } from "./useAgents";

const list = new Intl.ListFormat("en", { style: "long", type: "conjunction" });

/**
 * The emoji Mira and the agents reacted to a message with, each as a small chip with the
 * pictures of who gave it and how many did. Their names are in the chip's tooltip and in
 * what a screen reader reads.
 * @returns The message's reactions, or nothing when it has none.
 */
export function MessageReactions({
    reactions,
}: {
    readonly reactions: MiraMessage["reactions"];
}) {
    const agents = useAgents().data;
    if (!reactions?.length) return null;
    const picture = (name: string) =>
        name === MIRA.name
            ? ("mira" as const)
            : agents?.find((agent) => agent.name.toLowerCase() === name.toLowerCase());
    return (
        <ul aria-label="Reactions" className="mt-1.5 flex max-w-full flex-wrap gap-1.5">
            {reactions.map((reaction) => {
                const who = list.format(reaction.agents);
                return (
                    <li
                        key={reaction.emoji}
                        title={`${who} reacted with ${reaction.emoji}`}
                        className="inline-flex items-center gap-1.5 rounded-full border border-primary-700 bg-surface-card py-0.5 pr-2 pl-1.5 text-xs text-primary-200"
                    >
                        <span aria-hidden="true" className="text-base leading-none">
                            {reaction.emoji}
                        </span>
                        <AgentFaces
                            agents={reaction.agents
                                .map(picture)
                                .filter((agent) => agent !== undefined)}
                            ring="ring-surface-card"
                        />
                        <span aria-hidden="true" className="font-semibold tabular-nums">
                            {reaction.agents.length}
                        </span>
                        <span className="sr-only">{`${reaction.emoji} from ${who}`}</span>
                    </li>
                );
            })}
        </ul>
    );
}
