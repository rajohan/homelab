import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    BookOpen,
    Brain,
    FileText,
    FlaskConical,
    GitBranch,
    Lightbulb,
    ListChecks,
    type LucideIcon,
} from "lucide-react";

import { api } from "../../api/client";

export type Entry = ToolContracts["mira_knowledge_library"]["output"]["rows"][number];
export type Page = ToolContracts["mira_knowledge_view"]["output"];
export type Edit = ToolContracts["mira_knowledge_save"]["input"];
export type Source = Edit["metadata"]["sources"][number];
export type Summary = ToolContracts["mira_knowledge_import"]["input"];
export type Hit = ToolContracts["mira_knowledge_lookup"]["output"]["rows"][number];
export type Kind = NonNullable<Entry["kind"]>;
export type Status = Edit["metadata"]["status"];
export type PickPage = (id: string, history?: boolean, archived?: boolean) => void;
export type View = "overview" | "library" | "review" | "graph" | "history" | "memory";

export const kinds: Record<Kind, [string, LucideIcon, string]> = {
    wiki: ["Wiki", BookOpen, "Article"],
    documentation: ["Documentation", FileText, "Documentation"],
    decision: ["Decisions", GitBranch, "Decision"],
    lesson: ["Lessons", Lightbulb, "Lesson"],
    runbook: ["Runbooks", ListChecks, "Runbook"],
    research: ["Research", FlaskConical, "Research"],
};
export const categories = Object.keys(kinds) as Kind[];
export const sections: Record<View, string> = {
    overview: "Overview",
    library: "Library",
    review: "Review",
    graph: "Graph",
    history: "History",
    memory: "Memory",
};
export const statuses = {
    verified: ["Verified", "positive"],
    reviewed: ["Agent reviewed", "info"],
    chat: ["From chat", "info"],
    conflicting: ["Conflicting", "danger"],
    unverified: ["Unverified", "neutral"],
    stale: ["Stale", "warning"],
} as const;
export const baseKey = ["operations", "mira", "knowledge"] as const;
export const knowledge = api.mira.knowledge;
export const areas = ["Homelab", "Home", "Personal", "Projects", "Research"];
export const kindOptions = categories.map((value) => ({ value, label: kinds[value][2] }));

/** Load summaries only. A graph needs all nodes, including those outside the virtual viewport.
 * @param archived - Select the reversible page archive.
 * @returns A cancellable query shared by the library and all of its inspectors.
 */
export function libraryQuery(archived = false) {
    return {
        queryKey: [...baseKey, "library", archived],
        queryFn: async ({ signal }: { signal: AbortSignal }) => {
            const all: Entry[] = [];
            let before: string | null = null;
            do {
                const batch = await knowledge.library.query(
                    { archived, before },
                    { signal }
                );
                all.push(...batch.rows);
                before = batch.nextCursor;
            } while (before);
            return all.toSorted(
                (a, b) =>
                    Date.parse(b.updatedAt) - Date.parse(a.updatedAt) ||
                    b.id.localeCompare(a.id)
            );
        },
    };
}

/** Resolve the same symbol in lists, links and graph nodes.
 * @param entry - Saved memory or a typed page.
 * @returns A Lucide icon for the entry.
 */
export function symbol(entry: Entry) {
    return entry.kind ? kinds[entry.kind][1] : Brain;
}

/** Return a state and short, truthful label for one row.
 * @param entry - Current page metadata and release synchronization status.
 * @returns Badge label and color, or no badge for ordinary memories.
 */
export function state(entry: Entry) {
    if (entry.conflict) return statuses.conflicting;
    if (entry.general) return ["Standing", "info"] as const;
    if (entry.status === "unverified" && entry.editor === "release")
        return ["Release", "info"] as const;
    if (entry.status === "verified" && entry.kind === "decision")
        return ["Confirmed", "positive"] as const;
    return entry.status ? statuses[entry.status] : undefined;
}

/** Group outgoing links and backlinks once so every graph view has the same scope.
 * @param entries - The active, owner-scoped catalogue.
 * @returns An index and the review reason for each page that needs attention.
 */
export function indexLibrary(entries: Entry[]) {
    const byId = new Map(entries.map((e) => [e.id, e]));
    const from = new Map<string, Entry[]>();
    const titles = new Map<string, number>();
    const key = (entry: Entry) =>
        entry.title.trim().toLocaleLowerCase().replaceAll(/\s+/gu, " ");
    for (const page of entries) {
        titles.set(key(page), (titles.get(key(page)) ?? 0) + 1);
        for (const id of page.links) {
            const links = from.get(id) ?? [];
            links.push(page);
            from.set(id, links);
        }
    }
    return { byId, from, titles, key };
}
export type Library = ReturnType<typeof indexLibrary>;

export interface Review {
    label: string;
    group: "operator" | "library";
}

/** Flag evidence gaps without declaring a fact false because of its age.
 * @param page - Page to check.
 * @param index - Current pages and link targets.
 * @returns The most actionable reason for a review, if any.
 */
export function reviewReason(page: Entry, index: Library): Review | undefined {
    if (!page.kind) return;
    if (page.conflict) return { group: "operator", label: "Release changed" };
    if (page.status === "conflicting")
        return { group: "operator", label: "Conflicting evidence" };
    if (page.kind === "decision" && page.status !== "verified" && page.status !== "chat")
        return { group: "operator", label: "Review decision" };
    if (page.status === "stale") return { group: "library", label: "Check freshness" };
    if (page.links.some((link) => !index.byId.has(link)))
        return { group: "library", label: "Missing link" };
    if ((index.titles.get(index.key(page)) ?? 0) > 1)
        return { group: "library", label: "Similar title" };
    if (page.kind === "decision" || page.editor === "release") return;
    if (page.sources === 0 && !page.origin)
        return { group: "library", label: "Missing source" };
    if (page.status === "unverified") return { group: "library", label: "Check sources" };
    if (page.links.length === 0 && !index.from.get(page.id)?.length)
        return { group: "library", label: "No connections" };
    return;
}

/** Keep document links usable when downloaded or followed from an inspector.
 * @param page - A page in the collection.
 * @returns A stable link to its current content.
 */
export function pageUrl(page: Pick<Entry, "id" | "origin">) {
    const manual = page.origin?.match(/^docs\/([a-z][a-z0-9-]{0,79})\.md$/u)?.[1];
    return manual ? "/knowledge?manual=" + manual : "/knowledge?page=" + page.id;
}
