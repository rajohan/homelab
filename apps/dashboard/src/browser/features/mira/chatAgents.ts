import { parseMarkdown } from "@homelab/markdown/syntax";
import type { Nodes } from "mdast";
import { createContext } from "react";

import type { PicturedAgent } from "./agentAppearance";

/** An agent a chat message can address by name, with its picture. */
export interface AddressableAgent extends PicturedAgent {
    readonly name: string;
    readonly role: string;
}

/** Who a message in a channel's thread can name: its leader and members alone. */
export interface ChatAddressees {
    /** The agents a message can name. */
    readonly agents: readonly AddressableAgent[];
    /** Whether `@Mira` names Mira, which she does only as the thread's leader. */
    readonly mira: boolean;
    /** Distinct recipients of @all, even while agent profiles load. */
    readonly recipients: number;
}

/** Who Mira's chat composer suggests after @. Absent outside a channel's thread, where @
 * only completes dates.
 */
export const ChatAgentsContext = createContext<ChatAddressees | null>(null);

/** The Markdown the chat composer would send, so it marks only names the message
 * addresses. Absent outside the chat.
 */
export const ChatDraftContext = createContext("");

/** An @name where the server reads one: at the start or after white space, an opening
 * bracket or an emphasis marker, up to 32 letters, digits, hyphens or underscores.
 */
export const AGENT_MENTION =
    /(?<=^|[\p{White_Space}([{*~])@([\p{Alphabetic}\p{N}_-]{1,32})(?![\p{Alphabetic}\p{N}_-])/gu;

/** The names a message addresses, read from its Markdown as the server reads them:
 * every @name that {@link AGENT_MENTION} finds in its text, so not in code, HTML or a
 * link's address. What comes before a stretch of text decides whether an @name opening
 * it counts, even when that is the markup that opens it.
 * @param markdown - The message as it would be sent.
 * @returns The lower-case names.
 */
export function addressedNames(markdown: string): ReadonlySet<string> {
    const names = new Set<string>();
    const pending: Nodes[] = [parseMarkdown(markdown)];
    for (let node = pending.pop(); node; node = pending.pop()) {
        if (node.type === "text" && node.position) {
            const start = node.position.start.offset ?? 0;
            const from = Math.max(start - 1, 0);
            const prose = markdown.slice(from, node.position.end.offset);
            for (const match of prose.matchAll(AGENT_MENTION))
                if (from + match.index >= start) names.add(match[1]!.toLowerCase());
        }
        if ("children" in node) pending.push(...node.children.toReversed());
    }
    return names;
}
