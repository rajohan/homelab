import { documentParts } from "./document";

type Section = {
    value: string;
    label: string;
    part: number;
    position: number;
    line: number;
};

/** Index Markdown headings across lazy parts. Skip fenced code and keep duplicate anchors unique.
 * @param markdown - Stored Markdown including any title.
 * @param title - Page title already displayed in the Inspector.
 * @returns Section choices and exact source positions for navigating by slug or line.
 */
export function outline(markdown: string, title: string) {
    const skip = markdown.startsWith("# " + title + "\n");
    const content = skip ? markdown.slice(title.length + 3) : markdown;
    const parts = documentParts(content);
    const sections: Section[] = [];
    const starts: number[] = [];
    const used = new Set<string>();
    let line = skip ? 2 : 1;
    for (const [part, body] of parts.entries()) {
        starts.push(line);
        let position = 0;
        let fence: string | undefined;
        for (const row of body.split("\n")) {
            const mark = /^ {0,3}(\u0060{3,}|~{3,})/u.exec(row)?.[1];
            if (mark) {
                if (!fence) fence = mark;
                else if (mark.startsWith(fence) && row.trim() === mark) fence = undefined;
            }
            const heading = !fence && /^ {0,3}#{1,6}\s+(.+)$/u.exec(row)?.[1];
            if (heading) {
                const label = heading
                    .replaceAll(/\[([^\]\n]+)\]\([^\n)]*\)/gu, "$1")
                    .replaceAll(/[*\u0060]/gu, "")
                    .trim();
                const base =
                    label
                        .toLowerCase()
                        .replaceAll(/[^\p{L}\p{M}\p{N} _-]/gu, "")
                        .replaceAll(" ", "-")
                        .slice(0, 330) || "heading";
                let value = base;
                let suffix = 1;
                while (used.has(value)) value = base + "-" + suffix++;
                used.add(value);
                sections.push({
                    value,
                    label: label.slice(0, 140),
                    line,
                    part,
                    position,
                });
                position++;
            }
            line++;
        }
        line--;
    }
    return { sections, starts, parts };
}
