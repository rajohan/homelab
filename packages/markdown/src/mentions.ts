import type { ElementContent, Root } from "hast";
import { SKIP, visit } from "unist-util-visit";

declare module "hast" {
    interface ElementData {
        /** Distinct task numbers collected from this document's rendered prose. */
        taskReferences?: string;
    }
}

/** Check an ISO calendar day, including leap years, without shifting time zones.
 * @param value - ISO calendar date.
 * @returns Whether the date exists.
 */
export function isCalendarDay(value: string) {
    if (!/^\d{4}-\d{2}-\d{2}$/.test(value)) return false;
    const instant = new Date(value + "T12:00:00Z");
    return (
        Number.isFinite(instant.valueOf()) && instant.toISOString().slice(0, 10) === value
    );
}

const months = [
    "jan januar january",
    "feb februar february",
    "mar mars march",
    "apr april",
    "mai may",
    "jun juni june",
    "jul juli july",
    "aug august",
    "sep sept september",
    "okt oktober oct october",
    "nov november",
    "des desember dec december",
];
const monthIndex = new Map(
    months.flatMap((names, index) =>
        names.split(" ").map((name) => [name, index + 1] as const)
    )
);
const monthName =
    "(?:" +
    [...monthIndex.keys()].toSorted((a, b) => b.length - a.length).join("|") +
    ")";
const sp = String.raw`[\t \u00a0]`;
const sep = `(?:${sp}*[./-]${sp}*|${sp}+)`;
const number = /[1-9]\d{0,9}/.source;
const patterns = [
    String.raw`(?:pr|pull${sp}+request)${sp}*#(?<pr>${number})`,
    String.raw`#(?<task>${number})`,
    /(?<iso>\d{4}-\d{2}-\d{2})/.source,
    String.raw`(?<day>\d{1,2})${sep}(?<month>\d{1,2}|${monthName}\.?)${sep}(?<year>\d{4})`,
    String.raw`(?<first>${monthName})\.?${sp}+(?<ordinal>\d{1,2})(?:st|nd|rd|th)?,?${sp}+(?<last>\d{4})`,
];
const pattern = new RegExp(
    String.raw`(?<![\p{L}\p{N}_/@#-]|\d\.)(?:${patterns.join("|")})(?![\p{L}\p{N}_/]|[.-]\d)`,
    "giu"
);
export interface MarkdownMention {
    start: number;
    end: number;
    kind: "task" | "day" | "pr";
    value: string;
    href: string;
}

/** Locate dashboard references without changing the spelling of the original Markdown.
 * @param text - Plain prose from the editor or renderer.
 * @returns Offsets and canonical destinations for syntactically valid references.
 */
export function markdownMentions(text: string): MarkdownMention[] {
    const found: MarkdownMention[] = [];
    for (const match of text.matchAll(pattern)) {
        const parts = match.groups!;
        let kind: MarkdownMention["kind"] = "day";
        if (parts.pr) kind = "pr";
        else if (parts.task) kind = "task";
        let value = parts.pr ?? parts.task ?? parts.iso;
        if (!value) {
            const month = (parts.month ?? parts.first)!.replace(/\.$/, "").toLowerCase();
            value = [
                parts.year ?? parts.last,
                String(monthIndex.get(month) ?? month).padStart(2, "0"),
                (parts.day ?? parts.ordinal)!.padStart(2, "0"),
            ].join("-");
        }
        if (kind === "day" && !isCalendarDay(value)) continue;
        const prefix = {
            task: "/tasks?task=",
            day: "/calendar?day=",
            pr: "https://github.com/rajohan/homelab/pull/",
        }[kind];
        found.push({
            start: match.index,
            end: match.index + match[0].length,
            kind,
            value,
            href: prefix + value,
        });
    }
    return found;
}

/** Identify references in rendered prose while leaving code and explicit links intact.
 * @returns A rehype transformer.
 */
export function dashboardMentions() {
    return (tree: Root) => {
        const tasks = new Set<string>();
        visit(tree, (node, index, parent) => {
            if (
                node.type === "element" &&
                ["a", "pre", "code", "kbd", "samp"].includes(node.tagName)
            )
                return SKIP;
            if (node.type !== "text" || index === undefined || parent?.type !== "element")
                return;
            const chunks: ElementContent[] = [];
            let previous = 0;
            for (const { start, end, kind, href, value } of markdownMentions(
                node.value
            )) {
                if (kind === "task") tasks.add(value);
                if (previous < start)
                    chunks.push({
                        type: "text",
                        value: node.value.slice(previous, start),
                    });
                chunks.push({
                    type: "element",
                    tagName: "a",
                    properties: { href, dataDashboardReference: kind },
                    children: [{ type: "text", value: node.value.slice(start, end) }],
                });
                previous = end;
            }
            if (chunks.length === 0) return;
            if (previous < node.value.length)
                chunks.push({ type: "text", value: node.value.slice(previous) });
            parent.children.splice(index, 1, ...chunks);
            return index + chunks.length;
        });
        if (tasks.size > 0) {
            tree.children = [
                {
                    type: "element",
                    tagName: "div",
                    properties: {},
                    data: { taskReferences: [...tasks].toSorted().join(",") },
                    children: tree.children.filter((child) => child.type !== "doctype"),
                },
            ];
        }
    };
}
