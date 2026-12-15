import { nameToEmoji } from "gemoji";

/** Locate known shortcodes without consuming a possible start after an unknown name.
 * @param text - Plain text outside code spans.
 * @returns Non-overlapping replacements with UTF-16 offsets for the editor.
 */
export function emojiReplacements(text: string) {
    const matches = [];
    const pattern = /:(\+1|[-\w]+):/g;
    for (let match = pattern.exec(text); match; match = pattern.exec(text)) {
        const name = match[1]!;
        if (Object.hasOwn(nameToEmoji, name))
            matches.push({
                start: match.index,
                length: match[0].length,
                emoji: nameToEmoji[name]!,
            });
        else pattern.lastIndex = match.index + match[0].length - 1;
    }
    return matches;
}
