import type { MiraMessage, MiraReaction } from "@homelab/contracts/mira";

/** Present the spoken and written versions of a reply in one bubble.
 * @param messages - Chat messages and provisional speech in display order.
 * @param reactions - Keep captions with their own reactions directly accessible.
 * @param focus - Search results can link to the original spoken line.
 * @returns Visible messages and the alternate spoken version of each linked reply.
 */
export function groupReadbacks(
    messages: MiraMessage[],
    reactions: ReadonlyMap<string, readonly MiraReaction[]>,
    focus?: string
) {
    const spoken = new Map<string, MiraMessage>();
    const replies = new Set<string>();
    const shown = messages.filter((line) => {
        if (line.role === "user") replies.clear();
        else if (!line.speechId && line.state === "completed" && line.content)
            replies.add(line.id);

        const reply = line.spokenFor;
        if (
            !reply ||
            !line.speechId ||
            line.role !== "assistant" ||
            !replies.has(reply) ||
            spoken.has(reply) ||
            line.id === focus ||
            reactions.get(line.id)?.length ||
            line.attachmentIds.length > 0 ||
            (line.state !== "completed" && line.state !== "streaming")
        )
            return true;
        spoken.set(reply, line);
        return false;
    });
    return { shown, spoken };
}
