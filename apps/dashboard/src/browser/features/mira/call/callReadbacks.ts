import type { MiraMessage, MiraReaction } from "@homelab/contracts/mira";
import { markdownPreview } from "@homelab/markdown/preview";

// A list label can become a pause and its value can end a sentence when read
// aloud. Keep questions, signs, numeric separators, units and every word.
function wording(text: string) {
    return text
        .normalize()
        .replace(/^I[’']m /u, "I am ")
        .replaceAll(/\s+/gu, " ")
        .trim()
        .replaceAll(/(?<=\p{L})[.,!:](?= |$)/gu, "")
        .replaceAll(/(?<=\p{N})[.,!](?= \p{L}|$)/gu, "");
}

// A speaker can move each count before its label and avoid naming the same
// subjects twice. Generate only ordered readings of a flat numeric list.
// Do not compare bags of words or numbers: that would hide swapped values.
function countReadings(markdown: string, literal: string) {
    const readings = new Set([literal]);
    const lines = markdown
        .trim()
        .split(/\r?\n/u)
        .filter((line) => line.trim());
    if (lines.length < 2 || lines.length > 13) return readings;
    const intro = /^[*+-] /u.test(lines[0]!)
        ? ""
        : wording(lines.shift()!.replaceAll("**", ""));
    const labels: string[] = [];
    const counts: string[] = [];
    const original = [intro];
    for (const line of lines) {
        const match =
            /^[*+-] ([\p{L}\p{M}][\p{L}\p{M} -]{0,63}): (\d+(?: (?:av|of|out of) \d+|\/\d+| ?%)?)$/u.exec(
                line.trim().replaceAll("**", "")
            );
        if (!match) return readings;
        const label = match[1]!;
        const count = match[2]!;
        original.push(label, count);
        labels.push(
            label.replace(/^\p{Lu}(?=\p{Ll})/u, (letter) => letter.toLowerCase())
        );
        counts.push(count);
    }
    if (labels.length < 2 || original.join(" ").trim() !== literal) return readings;
    const items = labels.map((label, i) => counts[i] + " " + label);
    for (const conjunction of ["og", "and"]) {
        const join = (words: string[]) =>
            words.slice(0, -1).join(" ") + " " + conjunction + " " + words.at(-1);
        const list = join(items);
        readings.add((intro + " " + list).trim());
        // Only omit the exact, repeated subject in "All X and Y are ...".
        const all = conjunction === "og" ? "Alle" : "All";
        const subject = all + " " + join(labels) + " ";
        if (intro.startsWith(subject))
            readings.add(all + " " + intro.slice(subject.length) + " " + list);
    }
    return readings;
}

// One immutable reply can be compared on each incoming speech fragment.
const previews = new WeakMap<MiraMessage, ReadonlySet<string>>();
function answerWords(answer: MiraMessage) {
    let words = previews.get(answer);
    if (words === undefined) {
        words = countReadings(answer.content, wording(markdownPreview(answer.content)));
        previews.set(answer, words);
    }
    return words;
}

// Speech can repeat a shared predicate after each counted subject. Keep the
// order, the exact predicate and each number next to its own subject.
function countedSentence(text: string) {
    if (text.length > 600 || /[?\n]/u.test(text)) return text;
    const subjects = text.split(" og ");
    if (subjects.length < 2 || subjects.length > 6) return text;
    const predicate = / er [\p{L}]+$/u.exec(subjects.at(-1)!)?.[0];
    if (!predicate) return text;
    const names: string[] = [];
    for (const subject of subjects) {
        const name = subject.endsWith(predicate)
            ? subject.slice(0, -predicate.length)
            : subject;
        if (!/^(?:[Aa]lle )?\d+(?: av \d+)? \p{L}+$/u.test(name)) return text;
        // Both indefinite and definite plurals occur after "alle <count>".
        names.push(name.replace(/^([Aa]lle \d+ \p{Ll}{4,})ene$/u, "$1er"));
    }
    return names.join(" og ") + predicate;
}

// A transcript can spell out a number even when the writer used digits.
// Only replace a whole word when the corresponding number occurs in the reply.
const spokenCounts = new Map<string, string>();
for (const [units, decades, join] of [
    [
        "zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen",
        "twenty thirty forty fifty sixty seventy eighty ninety",
        "-",
    ],
    [
        "null én to tre fire fem seks sju åtte ni ti elleve tolv tretten fjorten femten seksten sytten atten nitten",
        "tjue tretti førti femti seksti sytti åtti nitti",
        "",
    ],
] as const) {
    const small = units.split(" ");
    for (const [n, value] of small.entries()) spokenCounts.set(value, String(n));
    for (const [i, value] of decades.split(" ").entries()) {
        const tens = (i + 2) * 10;
        spokenCounts.set(value, String(tens));
        for (let n = 1; n <= 9; n++)
            spokenCounts.set(
                value + join + (n === 1 && join === "" ? "en" : small[n]!),
                String(tens + n)
            );
    }
}

function spokenNumbers(original: string, caption: string) {
    if (!/\d/u.test(original)) return caption;
    const tokens = original.split(" ");
    return caption
        .split(" ")
        .map((word, i) => {
            const count = spokenCounts.get(word.toLowerCase());
            return count !== undefined && tokens[i] === count ? count : word;
        })
        .join(" ");
}

function narration(text: string) {
    if (text.startsWith("Jeg "))
        return text.replace(/ nå og /u, " og ").replace(/ og gir deg /u, " og gir ");
    return text.replace(/^I(?:[’']ve| have) started (?=\p{Ll}+ing )/u, "I am ");
}

function readback(answer: MiraMessage, caption: string) {
    const readings = answerWords(answer);
    if (readings.has(caption)) return true;
    if (caption.length > 600 || /[?]/u.test(caption)) return false;
    for (const original of readings) {
        if (original.length > 600 || original.includes("?")) continue;
        const reading = spokenNumbers(original, caption);
        if (countedSentence(original) === countedSentence(reading)) return true;
        // A spoken progress report can introduce the same action as just
        // started. Every remaining word must agree, including the target.
        if (narration(original) === narration(reading)) return true;
    }
    return false;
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
        if (words.length < 20 || !readback(answer, words)) return true;
        spoken.add(answer.id);
        return false;
    });
    return { shown, spoken };
}
