import { type Gemoji, gemoji } from "gemoji";

// Newer Unicode sequences missing from the shared Markdown aliases.
const additions: Record<string, Record<string, string>> = {
    "Smileys & Emotion": {
        "🙂‍↔️": "shaking head horizontally",
        "🙂‍↕️": "shaking head vertically",
        "🫩": "face with bags under eyes",
    },
    "People & Body": {
        "🧑‍🧑‍🧒": "family two adults and child",
        "🧑‍🧑‍🧒‍🧒": "family two adults and children",
        "🧑‍🧒": "family adult and child",
        "🧑‍🧒‍🧒": "family adult and children",
        "🫆": "fingerprint",
    },
    "Animals & Nature": { "🐦‍🔥": "phoenix", "🪾": "leafless tree" },
    "Food & Drink": { "🍋‍🟩": "lime", "🍄‍🟫": "brown mushroom", "🫜": "root vegetable" },
    Objects: { "🪉": "harp", "⛓️‍💥": "broken chain", "🪏": "shovel" },
    Symbols: { "🫟": "splatter" },
    Flags: { "🇨🇶": "flag Sark" },
};
const extra = Object.entries(additions).flatMap(([category, items]) =>
    Object.entries(items).map(([emoji, description]) => ({
        emoji,
        description,
        names: [],
        tags: [],
        category,
    }))
);
const right = gemoji
    .filter((item) => /^(🚶|🧎|🏃|[🧑👨👩]‍[🦯🦼🦽])/u.test(item.emoji))
    .map((item) => ({
        ...item,
        emoji: item.emoji + "‍➡️",
        description: item.description + " facing right",
    }));
export const catalog = [
    ...new Map(
        [...gemoji, ...extra, ...right].map((item) => [item.emoji, item])
    ).values(),
];
export const groups = [...new Set(catalog.map((item) => item.category))];
export const tones = ["", "🏻", "🏼", "🏽", "🏾", "🏿"];
const pairs: Record<string, string> = {
    "🤝": "🫱‍🫲",
    "👭": "👩‍🤝‍👩",
    "👫": "👩‍🤝‍👨",
    "👬": "👨‍🤝‍👨",
    "💏": "🧑‍❤️‍💋‍🧑",
    "💑": "🧑‍❤️‍🧑",
};

/** Apply the selected tones using the compact or two-person Unicode sequence.
 * @param emoji - Base sequence from the catalog.
 * @param first - First person's modifier, or empty for default.
 * @param second - Optional second modifier for a pair.
 * @returns A complete emoji, leaving families and unmodifiable symbols alone.
 */
export function toned(emoji: string, first: string, second = first) {
    if (
        !first ||
        !/^\p{Emoji_Modifier_Base}/u.test(emoji) ||
        (/[👪👧👦🧒]/u.test(emoji) && emoji.includes("‍")) ||
        emoji === "👪"
    )
        return emoji;
    let pair = pairs[emoji] ?? emoji;
    if (/^[👯🤼]/u.test(emoji)) {
        let actor = "🧑";
        if (emoji.includes("♀")) actor = "👩";
        else if (emoji.includes("♂")) actor = "👨";
        pair = actor + "‍" + (emoji.startsWith("👯") ? "🐰" : "🫯") + "‍" + actor;
    }
    if (
        (first !== second || pair === emoji) &&
        /[🧑👨👩🫲]$/u.test(pair) &&
        pair.includes("‍")
    )
        return pair.replace(/^(.)/u, "$1" + first) + second;
    return emoji.replace(/^(.)\uFE0F?/u, "$1" + first);
}

/** Search descriptive names, keywords and the same aliases used when writing Markdown.
 * @param item - One entry in the picker.
 * @param term - Lowercase operator search text.
 * @returns Whether this entry should remain visible.
 */
export function matchesEmoji(item: Gemoji, term: string) {
    return [item.description, ...item.names, ...item.tags, item.emoji].some((name) =>
        name.toLowerCase().includes(term)
    );
}
