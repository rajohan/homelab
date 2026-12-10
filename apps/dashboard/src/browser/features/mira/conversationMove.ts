/** Where a conversation can move: into a channel, or to an agent or Mira (`null`). */
export type Destination =
    | { readonly to: "channel"; readonly channel: string }
    | { readonly to: "agent"; readonly agent: string | null };

/** Where a conversation is: its channel and the agent that answers it, each `null` for
 * none. Outside a channel, no agent is Mira. */
export interface Placement {
    readonly channel: string | null;
    readonly agent: string | null;
}

/**
 * Where a conversation is, as the server reports it.
 * @param chat - The conversation, or the result of moving it.
 * @returns Its channel and agent.
 */
export function placement(chat: {
    readonly channelId?: string | null;
    readonly agentId?: string | null;
}): Placement {
    return { channel: chat.channelId ?? null, agent: chat.agentId ?? null };
}

/**
 * Whether a move would leave a conversation where it is.
 * @param at - Where it is.
 * @param destination - Where it would go.
 * @returns Whether it is already there.
 */
export function isAt(at: Placement, destination: Destination): boolean {
    return destination.to === "channel"
        ? at.channel === destination.channel
        : at.channel === null && at.agent === destination.agent;
}

/**
 * The move that takes a conversation back where it was: into its channel again, or to
 * its agent or Mira.
 * @param before - Where it was.
 * @returns The move.
 */
export function undoMove(before: Placement): Destination {
    return before.channel
        ? { to: "channel", channel: before.channel }
        : { to: "agent", agent: before.agent };
}

/**
 * What the server is asked for a move.
 * @param destination - Where the conversation goes.
 * @returns The channel, or the agent, which Mira leaves out.
 */
export function moveInput(destination: Destination): {
    readonly channel?: string;
    readonly agent?: string;
} {
    if (destination.to === "channel") return { channel: destination.channel };
    return destination.agent ? { agent: destination.agent } : {};
}

/**
 * The sidebar group a conversation is listed in: its channel, its agent, or Mira.
 * @param at - Where it is.
 * @returns The group's key, such as `agent:<id>`.
 */
export function groupOf(at: Placement): string {
    if (at.channel) return `channel:${at.channel}`;
    return at.agent ? `agent:${at.agent}` : "mira";
}
