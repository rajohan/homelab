import type { Entry, Library, Page } from "./library";
import { kinds, pageUrl, statuses } from "./library";

/** Display a calendar day without converting it across time zones.
 * @param date - A plain ISO date received from the service.
 * @returns The date in the same order as Dashboard timestamps.
 */
export function dayLabel(date: string) {
    return date.split("-").toReversed().join(".");
}

function lines(from: string, to: string, name: string) {
    if (from === to) return "";
    const old = from.split("\n");
    const next = to.split("\n");
    let end = old.length;
    let last = next.length;
    while (end && last && old[end - 1] === next[last - 1]) {
        end--;
        last--;
    }
    let a = 0,
        b = 0;
    const hunks = [
        "diff --git a/" + name + " b/" + name,
        "--- a/" + name,
        "+++ b/" + name,
    ];
    while (a < end || b < last) {
        if (a < end && b < last && old[a] === next[b]) {
            a++;
            b++;
            continue;
        }
        const first = a,
            start = b;
        // Use the next shared line as an anchor within a bounded look-ahead.
        // A complete rewrite stays linear in the length of the document.
        const ahead = new Map<string, number>();
        for (let i = b; i < Math.min(b + 64, last); i++) {
            const line = next[i]!;
            if (!ahead.has(line)) ahead.set(line, i);
        }
        let jump = 128;
        let left = Math.min(a + 64, end),
            right = Math.min(b + 64, last);
        for (let i = a; i < Math.min(a + 64, end); i++) {
            const match = ahead.get(old[i]!);
            if (match !== undefined && i - a + match - b < jump) {
                left = i;
                right = match;
                jump = i - a + match - b;
            }
        }
        hunks.push(
            "@@ -" +
                (left === first ? first : first + 1) +
                "," +
                (left - first) +
                " +" +
                (right === start ? start : start + 1) +
                "," +
                (right - start) +
                " @@"
        );
        while (a < left) hunks.push("-" + old[a++]);
        while (b < right) hunks.push("+" + next[b++]);
    }
    return hunks.join("\n") + "\n";
}

/** Compare the exact Markdown and the visible fields instead of counting a timestamp as an edit.
 * @param before - Earlier revision.
 * @param after - Current revision or a competing release file.
 * @returns Unified changes for the dashboard's existing patch viewer.
 */
export function pageDiff(before: Page, after: Page) {
    return lines(
        before.content,
        after.content,
        after.origin?.startsWith("docs/") ? after.origin : "page.md"
    );
}

/** Translate changed fields to the labels used in the reader rather than raw JSON.
 * @param before - Earlier content.
 * @param after - Current page.
 * @param index - Records the operator can currently see.
 * @returns Changed properties and their previous and current values.
 */
export function changedFields(before: Page, after: Page, index: Library) {
    const result: { label: string; from: string; to: string }[] = [];
    function compare(label: string, select: (page: Page) => string) {
        const from = select(before),
            to = select(after);
        if (from !== to) result.push({ label, from: from || "None", to: to || "None" });
    }
    compare("Title", (p) => p.title);
    compare("Standing memory", (p) => (p.general ? "Yes" : "No"));
    compare("Collection", (p) => (p.metadata ? kinds[p.metadata.kind][2] : "Memory"));
    compare("Area", (p) => p.metadata?.area ?? "");
    compare("Visibility", (p) => (p.metadata?.private ? "Only me" : "Shared"));
    compare("Status", (p) => {
        if (!p.metadata) return "";
        return p.metadata.status === "verified" && p.metadata.kind === "decision"
            ? "Confirmed"
            : statuses[p.metadata.status][0];
    });
    compare("Checked", (p) => (p.metadata?.checked ? dayLabel(p.metadata.checked) : ""));
    compare(
        "Related pages",
        (p) =>
            p.metadata?.links
                .map((id) => index.byId.get(id)?.title ?? "Unavailable page")
                .join(", ") ?? ""
    );
    compare(
        "Sources",
        (p) =>
            p.metadata?.sources
                .map((s) =>
                    [s.label, s.date && dayLabel(s.date), s.url, s.claim]
                        .filter(Boolean)
                        .join(" · ")
                )
                .join("\n") ?? ""
    );
    return result;
}

/** Address relationships by ID. A renamed target stays linked.
 * @param page - Current page.
 * @param index - Loaded catalogue without private content from other owners.
 * @returns The visible outbound targets.
 */
export function targets(page: Page, index: Library): Entry[] {
    return (page.metadata?.links ?? []).flatMap((id) => index.byId.get(id) ?? []);
}

/** Download a user-selected page and its citations without exporting other pages.
 * @param page - Saved version.
 * @param index - Current link labels.
 */
export function exportPage(page: Page, index: Library) {
    const lines = page.content.startsWith("# ")
        ? [page.content]
        : ["# " + page.title, "", page.content];
    const references = page.metadata?.sources ?? [];
    if (references.length > 0)
        lines.push(
            "",
            "## Sources",
            "",
            ...references.map(
                (source) =>
                    "- " +
                    [source.label, source.date, source.url, source.claim]
                        .filter(Boolean)
                        .join(" · ")
            )
        );
    const links = targets(page, index);
    if (links.length > 0)
        lines.push(
            "",
            "## Related",
            "",
            ...links.map((target) => "- " + target.title + " · " + pageUrl(target))
        );
    const blob = new Blob([lines.join("\n") + "\n"], {
        type: "text/markdown;charset=utf-8",
    });
    const link = document.createElement("a");
    const url = URL.createObjectURL(blob);
    link.href = url;
    link.download =
        (page.title.replaceAll(/[^\p{L}\p{N} _-]+/gu, " ").trim() || "Knowledge") +
        " - v" +
        page.version +
        ".md";
    link.click();
    globalThis.setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

/** Keep large manuals readable without rendering thousands of elements at once.
 * @param content - Original Markdown.
 * @returns Ordered text sections, preserving the original content and fenced blocks.
 */
export function documentParts(content: string) {
    if (content.length < 36_000) return [content];
    const result: string[] = [];
    let start = 0;
    let fence: string | undefined;
    for (const match of content.matchAll(
        /^(?: {0,3}(\u0060{3,}|~{3,})[^\n]*|#{1,4} |[ \t]*$)/gmu
    )) {
        const mark = match[1];
        if (mark) {
            if (!fence) fence = mark;
            else if (mark.startsWith(fence)) fence = undefined;
            continue;
        }
        if (fence || match.index - start < (match[0].startsWith("#") ? 14_000 : 23_500))
            continue;
        result.push(content.slice(start, match.index));
        start = match.index;
    }
    result.push(content.slice(start));
    return result;
}
