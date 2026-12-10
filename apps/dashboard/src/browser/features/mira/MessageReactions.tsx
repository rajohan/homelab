import type { MiraReaction } from "@homelab/contracts/mira";

import { MIRA, type PicturedAgent } from "./agentAppearance";
import { AgentFaces } from "./AgentFaces";
import { useAgents } from "./useAgents";

const list = new Intl.ListFormat("en", { style: "long", type: "conjunction" });

/**
 * The emoji a message was given, each as a small chip with the pictures of the agents who
 * gave it and how many reacted. Who reacted, the operator as "You", is in the chip's
 * tooltip and in what a screen reader reads. With `onToggle` a chip gives or takes back
 * the operator's own reaction, and shows as pressed while it is given.
 * @returns The message's reactions, or nothing when it has none.
 */
export function MessageReactions({
    reactions,
    onToggle,
}: {
    readonly reactions: readonly MiraReaction[];
    readonly onToggle?: ((emoji: string) => void) | undefined;
}) {
    const agents = useAgents().data;
    if (reactions.length === 0) return null;
    return (
        <ul aria-label="Reactions" className="mt-1.5 flex max-w-full flex-wrap gap-1.5">
            {reactions.map((reaction) => {
                const mine = reaction.reactors.some((who) => who.kind === "operator");
                const others = reaction.reactors.filter((who) => who.kind !== "operator");
                const names = others.map((who) =>
                    who.kind === "mira" ? MIRA.name : (who.name ?? "An agent")
                );
                const label = `${list.format(mine ? ["You", ...names] : names)} reacted with ${reaction.emoji}`;
                const faces = others.flatMap<PicturedAgent | "mira">((who) => {
                    if (who.kind === "mira") return ["mira" as const];
                    const name = who.name?.toLowerCase();
                    return (
                        agents?.filter((agent) => agent.name.toLowerCase() === name) ?? []
                    );
                });
                const content = (
                    <>
                        <span aria-hidden="true" className="text-base leading-none">
                            {reaction.emoji}
                        </span>
                        <AgentFaces agents={faces} ring="ring-surface-card" />
                        <span aria-hidden="true" className="font-semibold tabular-nums">
                            {reaction.reactors.length}
                        </span>
                    </>
                );
                const chip = `inline-flex items-center gap-1.5 rounded-full border py-0.5 pr-2 pl-1.5 text-xs ${mine ? "border-accent-400 bg-accent-900 text-accent-100" : "border-primary-700 bg-surface-card text-primary-200"}`;
                return (
                    <li key={reaction.emoji}>
                        {onToggle ? (
                            <button
                                type="button"
                                aria-pressed={mine}
                                aria-label={label}
                                title={label}
                                onClick={() => onToggle(reaction.emoji)}
                                className={`${chip} min-h-11 cursor-pointer transition-colors pointer-fine:min-h-7 ${mine ? "" : "hover:bg-primary-700 hover:text-primary-50"}`}
                            >
                                {content}
                            </button>
                        ) : (
                            <span title={label} className={chip}>
                                {content}
                                <span className="sr-only">{label}</span>
                            </span>
                        )}
                    </li>
                );
            })}
        </ul>
    );
}
