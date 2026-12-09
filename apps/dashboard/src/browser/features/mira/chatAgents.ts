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

/** ASCII punctuation, which a backslash makes literal in Markdown. */
const ESCAPABLE = /[!-/:-@[-`{-~]/;

/** Count the backticks in the run that starts at an index.
 * @param text - Markdown.
 * @param at - Where the run starts.
 * @returns How many backticks it has, or 0.
 */
function ticks(text: string, at: number) {
    let end = at;
    while (text[end] === "`") end += 1;
    return end - at;
}

/** Find where code opened by a run of backticks ends: after the next run of as many.
 * @param text - Markdown.
 * @param from - Where the code's content starts.
 * @param run - How many backticks opened it.
 * @returns The index after the closing run, or null when nothing closes it.
 */
function codeEnd(text: string, from: number, run: number) {
    let at = from;
    while (at < text.length) {
        const count = ticks(text, at);
        if (count === run) return at + count;
        at += Math.max(count, 1);
    }
    return null;
}

/** The names a message addresses, read from its Markdown as the server reads them:
 * every @name outside code where {@link AGENT_MENTION} finds one. An escaped
 * backtick or @ is literal, so it opens no code and names no one.
 * @param markdown - The message as it would be sent.
 * @returns The lower-case names.
 */
export function addressedNames(markdown: string): ReadonlySet<string> {
    // Code and escaped backticks or @ become an apostrophe, before which no @name counts.
    let prose = "";
    let at = 0;
    while (at < markdown.length) {
        const c = markdown[at]!;
        const next = markdown[at + 1];
        if (c === "\\" && next !== undefined && ESCAPABLE.test(next)) {
            prose += c + (next === "`" || next === "@" ? "'" : next);
            at += 2;
        } else if (c === "`") {
            const run = ticks(markdown, at);
            at = codeEnd(markdown, at + run, run) ?? at + run;
            prose += "'";
        } else {
            prose += c;
            at += 1;
        }
    }
    return new Set(
        Array.from(prose.matchAll(AGENT_MENTION), (match) => match[1]!.toLowerCase())
    );
}
