import type { PicturedAgent } from "./agentAppearance";
import { AgentPicture } from "./AgentPicture";

/** How many members a channel shows before it counts the rest. */
const SHOWN = 3;

/**
 * A channel's agents as overlapping pictures, the first few and a count of the rest.
 * The names beside them carry the meaning, so the faces are hidden from assistive technology.
 * @returns The stacked faces, or nothing for a channel without members.
 */
export function AgentFaces({
    agents,
    ring = "ring-surface-heading",
}: {
    /** The agents, `mira` for Mira. */
    readonly agents: readonly (PicturedAgent | "mira")[];
    /** The ring that parts the pictures, in the colour of what they sit on. */
    readonly ring?: string;
}) {
    if (agents.length === 0) return null;
    const rest = agents.length - SHOWN;
    return (
        <span aria-hidden="true" className="flex shrink-0 items-center">
            {agents.slice(0, SHOWN).map((agent, index) => (
                <AgentPicture
                    key={agent === "mira" ? agent : agent.id}
                    agent={agent}
                    size="xs"
                    className={`ring-2 ${ring} ${index ? "-ml-1" : ""}`}
                />
            ))}
            {rest > 0 && (
                <span className="ml-1 text-[0.65rem] font-semibold text-primary-400">
                    +{rest}
                </span>
            )}
        </span>
    );
}
