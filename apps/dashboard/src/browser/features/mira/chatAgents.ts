import { createContext } from "react";

/** An agent a chat message can address by name. */
export interface AddressableAgent {
    readonly name: string;
    readonly role: string;
}

/** The agents Mira's chat composer suggests after @. Absent outside the chat, where @
 * only completes dates.
 */
export const ChatAgentsContext = createContext<readonly AddressableAgent[] | null>(null);

/** Names that always address someone in a conversation, besides the agents. */
export const ADDRESS_WORDS = ["all", "mira"] as const;

/** The Markdown the chat composer would send, so it marks only names the message
 * addresses. Absent outside the chat.
 */
export const ChatDraftContext = createContext("");

/** An @name where the server reads one: at the start or after white space, an opening
 * bracket or an emphasis marker, up to 32 letters, digits, hyphens or underscores.
 */
export const AGENT_MENTION =
    /(?<=^|[\p{White_Space}([{*~])@([\p{Alphabetic}\p{N}_-]{1,32})(?![\p{Alphabetic}\p{N}_-])/gu;

/** Code in Markdown: a run of backticks through the next run of as many. */
const CODE = /(?<!`)(`+)(?!`)[\s\S]*?(?<!`)\1(?!`)/g;

/** The names a message addresses, read from its Markdown as the server reads them:
 * every @name outside code where {@link AGENT_MENTION} finds one.
 * @param markdown - The message as it would be sent.
 * @returns The lower-case names.
 */
export function addressedNames(markdown: string): ReadonlySet<string> {
    const prose = markdown.replaceAll(CODE, "`");
    return new Set(
        Array.from(prose.matchAll(AGENT_MENTION), (match) => match[1]!.toLowerCase())
    );
}
