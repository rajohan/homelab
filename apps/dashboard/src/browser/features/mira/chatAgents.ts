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

/** An @name where the server reads one: at the start or after white space or an opening
 * bracket, up to 32 letters, digits, hyphens or underscores.
 */
export const AGENT_MENTION = /(?<=^|[\s([{])@([\p{L}\p{N}_-]{1,32})(?![\p{L}\p{N}_-])/gu;
