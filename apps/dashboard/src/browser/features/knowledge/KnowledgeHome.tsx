import { Badge, Button, EmptyState, OpenArrow, SectionHeader } from "@homelab/ui";
import { ArrowRight, CircleCheck, Clock3, Network, ScanSearch } from "lucide-react";

import { KnowledgeRow } from "./KnowledgeRow";
import {
    categories,
    type Entry,
    type Kind,
    kinds,
    type Review,
    type View,
} from "./library";

/** Browse topics first, then check the evidence behind changes that need attention.
 * @param props - Live catalogue, review reasons and actions for moving between views.
 * @returns Real category counts and the latest changes and review queue.
 */
export function KnowledgeHome({
    entries,
    review,
    selected,
    open,
}: {
    readonly entries: Entry[];
    readonly review: Map<string, Review>;
    readonly selected: string | undefined;
    readonly open: (view: View, kind?: Kind) => void;
}) {
    const pages = entries.filter((entry) => entry.kind);
    const pending = entries.filter((entry) => review.get(entry.id)?.group === "operator");
    const changed = entries.filter(
        (page) => page.editor !== "release" || page.hasHistory
    );
    const recent = (changed.length > 0 ? changed : pages).slice(0, 5);
    const topics = categories.map((kind) => ({
        kind,
        rows: pages.filter((entry) => entry.kind === kind),
    }));
    return (
        <div className="@container/knowledge space-y-4">
            <section className="overflow-clip rounded-2xl border border-primary-700 bg-surface-card">
                <header className="flex items-center justify-between gap-3 border-b border-primary-700 px-4 py-3 sm:px-5">
                    <div className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-1">
                        <h2 className="font-medium text-white">Collections</h2>
                        <span className="text-xs text-primary-400 tabular-nums">
                            {pages.length} {pages.length === 1 ? "page" : "pages"} ·{" "}
                            {entries.length - pages.length}{" "}
                            {entries.length - pages.length === 1 ? "memory" : "memories"}
                        </span>
                    </div>
                    <Button
                        size="sm"
                        icon={Network}
                        variant="secondary"
                        onClick={() => open("graph")}
                    >
                        Graph
                    </Button>
                </header>
                <div className="grid grid-cols-2 gap-px bg-primary-700/70 @min-[37rem]/knowledge:grid-cols-3 @min-[63rem]/knowledge:grid-cols-6">
                    {topics.map(({ kind, rows }) => {
                        const [name, Icon] = kinds[kind];
                        return (
                            <button
                                key={kind}
                                type="button"
                                onClick={() => open("library", kind)}
                                className="group relative isolate flex min-w-0 flex-col items-start gap-3 overflow-hidden bg-surface-card p-4 text-left transition-colors hover:bg-primary-800 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 sm:p-5"
                            >
                                <span className="absolute inset-0 -z-10 bg-[radial-gradient(ellipse_at_5%_0%,rgba(80,144,255,.10),transparent_72%)] opacity-50 group-hover:opacity-100 motion-safe:transition-opacity" />
                                <span className="flex w-full items-center justify-between">
                                    <Icon
                                        aria-hidden="true"
                                        size={20}
                                        className="text-accent-300 motion-safe:transition-transform motion-safe:group-hover:-translate-y-0.5"
                                    />
                                    <OpenArrow />
                                </span>
                                <span className="text-2xl leading-none font-semibold tracking-tight text-white tabular-nums">
                                    {rows.length}
                                </span>
                                <span className="-mt-1 text-sm font-medium wrap-anywhere text-primary-300 group-hover:text-white">
                                    {name}
                                </span>
                            </button>
                        );
                    })}
                </div>
            </section>
            <div className="grid min-w-0 gap-4 @min-[50rem]/knowledge:grid-cols-2">
                {[
                    {
                        title: "Recently updated",
                        view: "library" as const,
                        icon: Clock3,
                        items: recent,
                    },
                    {
                        title: "Needs your review",
                        view: "review" as const,
                        icon: ScanSearch,
                        items: pending,
                    },
                ].map(({ title, view, icon, items }) => (
                    <section
                        className="min-w-0 overflow-clip rounded-xl border border-primary-700 bg-surface-card"
                        key={view}
                    >
                        <div className="border-b border-primary-700 px-4 py-3 sm:px-5">
                            <SectionHeader
                                title={title}
                                icon={icon}
                                compactActions
                                badge={
                                    view === "review" && pending.length > 0 ? (
                                        <Badge tone="warning">{pending.length}</Badge>
                                    ) : undefined
                                }
                                actions={
                                    <Button
                                        variant="secondary"
                                        size="sm"
                                        icon={ArrowRight}
                                        onClick={() => open(view)}
                                    >
                                        View all
                                    </Button>
                                }
                            />
                        </div>
                        {items.length > 0 ? (
                            <div className="divide-y divide-primary-700">
                                {items.slice(0, 5).map((entry) => (
                                    <KnowledgeRow
                                        prefix={"knowledge-overview-" + view}
                                        key={entry.id}
                                        entry={entry}
                                        selected={selected}
                                        reason={
                                            view === "review"
                                                ? review.get(entry.id)
                                                : undefined
                                        }
                                    />
                                ))}
                            </div>
                        ) : (
                            <div className="p-4 sm:p-5">
                                <EmptyState
                                    compact
                                    title={
                                        view === "review"
                                            ? "No pending decisions or conflicts"
                                            : "No changes yet"
                                    }
                                    icon={CircleCheck}
                                />
                            </div>
                        )}
                    </section>
                ))}
            </div>
        </div>
    );
}
