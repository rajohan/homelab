import type { MiraMessage, MiraReaction } from "@homelab/contracts/mira";
import { markdownPreview } from "@homelab/markdown/preview";

// A list label can become a pause and its value can end a sentence when read
// aloud. Keep questions, signs, numeric separators, units and every word.
function wording(text: string) {
    return text
        .normalize()
        .replaceAll(/\s+/gu, " ")
        .trim()
        .replaceAll(/(?<=\p{L})[.,!:](?= |$)/gu, "")
        .replaceAll(/(?<=\p{N})[.,!](?= \p{L}|$)/gu, "");
}

// One immutable reply can be compared on each incoming speech fragment.
const previews = new WeakMap<MiraMessage, string>();
function answerWords(answer: MiraMessage) {
    let words = previews.get(answer);
    if (words === undefined) {
        words = wording(markdownPreview(answer.content));
        previews.set(answer, words);
    }
    return words;
}

/** Show a completed chat answer and its immediate spoken rendition as one reply.
 * @param messages - Visible chat and live captions in display order.
 * @param reactions - Keep separately reacted-to captions addressable.
 * @param focus - A search or notification can target a caption directly.
 * @returns Display rows and the ids of chat replies that also carry the phone icon.
 */
export function groupReadbacks(
    messages: MiraMessage[],
    reactions: ReadonlyMap<string, readonly MiraReaction[]>,
    focus?: string
) {
    const spoken = new Set<string>();
    const shown = messages.filter((line, index) => {
        if (
            !line.speechId ||
            line.role !== "assistant" ||
            line.id === focus ||
            reactions.get(line.id)?.length ||
            line.attachmentIds.length > 0 ||
            (line.state !== "completed" && line.state !== "streaming")
        )
            return true;

        const answer = messages[index - 1];
        if (
            !answer ||
            answer.role !== "assistant" ||
            answer.speechId ||
            answer.state !== "completed" ||
            !answer.content ||
            answer.content.length > 8000
        )
            return true;

        const delay = Date.parse(line.createdAt) - Date.parse(answer.createdAt);
        if (!(delay >= 0 && delay <= 120_000)) return true;

        const words = wording(line.content);
        if (words.length < 20 || words !== answerWords(answer)) return true;
        spoken.add(answer.id);
        return false;
    });
    return { shown, spoken };
}
