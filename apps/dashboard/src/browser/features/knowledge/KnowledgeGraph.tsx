import { Button, EmptyState, SectionHeader, Select } from "@homelab/ui";
import { BookOpen, GitFork, Link2, Network, Scan } from "lucide-react";
import { useState } from "react";

import { KnowledgeIcon } from "./KnowledgeIcon";
import { KnowledgeRow } from "./KnowledgeRow";
import { type Entry, type Library, type PickPage, symbol } from "./library";

function neighborhood(page: Entry, index: Library) {
    const incoming = index.from.get(page.id) ?? [];
    const linked = page.links.flatMap((id) => index.byId.get(id) ?? []);
    return { incoming, linked, all: [...new Set([...linked, ...incoming])] };
}

/** Explore immediate connections without an unreadable, unbounded graph.
 * @param props - Owner-scoped pages, link index and the inspector action.
 * @returns A keyboard-navigable neighborhood plus complete lists in both directions.
 */
export function KnowledgeGraph({
    entries,
    index,
    pick,
    selected,
}: {
    readonly entries: Entry[];
    readonly index: Library;
    readonly pick: PickPage;
    readonly selected: string | undefined;
}) {
    const [focus, setFocus] = useState<string>();
    const sorted = entries.toSorted(
        (a, b) =>
            b.links.length +
            (index.from.get(b.id)?.length ?? 0) -
            a.links.length -
            (index.from.get(a.id)?.length ?? 0)
    );
    const page = (focus && index.byId.get(focus)) || sorted[0];
    if (!page) return <EmptyState icon={Network} title="No pages to explore" />;
    const { all, linked, incoming } = neighborhood(page, index);
    const nearby = all.slice(0, 8);
    const rows = Math.max(1, Math.ceil(nearby.length / 2));
    const position = (i: number) => ({
        x: i % 2 === 0 ? 17 : 83,
        y: ((Math.floor(i / 2) + 0.5) / rows) * 100,
    });
    return (
        <div className="@container/graph space-y-4">
            <section className="rounded-2xl border border-primary-700 bg-surface-card">
                <div className="flex min-w-0 flex-col gap-3 px-4 pt-4 sm:px-5 @min-[32rem]/graph:flex-row @min-[32rem]/graph:items-center @min-[32rem]/graph:justify-between">
                    <h2 className="flex items-center gap-2 text-sm font-medium">
                        <Network size={18} className="text-accent-300" />
                        Connections
                    </h2>
                    <Select
                        icon={Scan}
                        className="min-w-0 @min-[32rem]/graph:max-w-[62%]"
                        value={page.id}
                        label="Center page"
                        options={entries
                            .toSorted((a, b) => a.title.localeCompare(b.title))
                            .map((item) => ({ value: item.id, label: item.title }))}
                        onChange={setFocus}
                    />
                </div>
                <div
                    className="relative mx-1 overflow-hidden bg-[radial-gradient(ellipse_at_center,rgba(64,144,255,.11),transparent_65%)]"
                    style={{ height: Math.max(220, rows * 94) }}
                >
                    <svg
                        className="pointer-events-none absolute inset-0 size-full"
                        viewBox="0 0 100 100"
                        preserveAspectRatio="none"
                        fill="none"
                        aria-hidden="true"
                    >
                        {nearby.map((neighbor, i) => {
                            const { x, y } = position(i);
                            const outgoing = page.links.includes(neighbor.id);
                            return (
                                <path
                                    key={neighbor.id}
                                    d={[
                                        "M 50 50 C",
                                        outgoing ? x : 50,
                                        50,
                                        outgoing ? 50 : x,
                                        y,
                                        x,
                                        y,
                                    ].join(" ")}
                                    className={
                                        outgoing
                                            ? "stroke-accent-400/65"
                                            : "stroke-primary-400/60"
                                    }
                                    strokeWidth="1.5"
                                    vectorEffect="non-scaling-stroke"
                                    strokeDasharray={outgoing ? undefined : "5 4"}
                                />
                            );
                        })}
                    </svg>
                    <button
                        type="button"
                        onClick={() => pick(page.id)}
                        title={"Read " + page.title}
                        className="group absolute top-1/2 left-1/2 flex w-[30%] max-w-48 -translate-1/2 flex-col items-center gap-2 rounded-xl border border-accent-400/60 bg-primary-900 px-2 py-4 shadow-[0_0_30px_rgba(45,128,240,.18)] transition-colors hover:bg-primary-800 focus-visible:outline-2 focus-visible:outline-accent-300"
                    >
                        <KnowledgeIcon
                            icon={symbol(page)}
                            className="text-accent-300 motion-safe:transition-transform motion-safe:group-hover:scale-110"
                        />
                        <span className="line-clamp-3 text-xs font-medium wrap-anywhere @min-[38rem]/graph:text-sm">
                            {page.title}
                        </span>
                        <span className="inline-flex items-center gap-1 text-xs text-primary-400">
                            <Link2 size={14} />
                            {all.length}
                        </span>
                    </button>
                    {nearby.map((neighbor, i) => {
                        const { x, y } = position(i);
                        return (
                            <button
                                type="button"
                                key={neighbor.id}
                                title={neighbor.title}
                                aria-label={"Center on " + neighbor.title}
                                onClick={() => setFocus(neighbor.id)}
                                style={{ left: x + "%", top: y + "%" }}
                                className="group absolute flex w-[29%] max-w-56 -translate-1/2 flex-col items-center gap-1.5 rounded-lg border border-primary-700 bg-primary-900 p-2 text-primary-200 hover:border-accent-400/60 hover:bg-primary-800 focus-visible:outline-2 focus-visible:outline-accent-300 motion-safe:transition motion-safe:hover:scale-[1.025] @min-[38rem]/graph:flex-row @min-[38rem]/graph:gap-2 @min-[38rem]/graph:p-3 @min-[38rem]/graph:text-left"
                            >
                                <KnowledgeIcon
                                    icon={symbol(neighbor)}
                                    size={16}
                                    className="shrink-0 text-primary-400 group-hover:text-accent-300"
                                />
                                <span className="line-clamp-2 min-w-0 text-xs leading-4 wrap-anywhere @min-[38rem]/graph:text-sm">
                                    {neighbor.title}
                                </span>
                            </button>
                        );
                    })}
                </div>
                <div className="flex flex-wrap items-center justify-between gap-3 border-t border-primary-700 p-4 sm:px-5">
                    <span className="flex flex-wrap items-center gap-3 text-xs text-primary-300">
                        <span className="flex items-center gap-2">
                            <span className="h-px w-5 bg-accent-400" /> Links{" "}
                            {linked.length}
                        </span>
                        <span className="flex items-center gap-2">
                            <span className="w-5 border-t border-dashed border-primary-400" />{" "}
                            Backlinks {incoming.length}
                        </span>
                        {all.length > nearby.length && (
                            <span>
                                {nearby.length} of {all.length} shown
                            </span>
                        )}
                    </span>
                    <Button
                        icon={BookOpen}
                        variant="secondary"
                        size="sm"
                        className="@max-[28rem]/graph:w-full"
                        onClick={() => pick(page.id)}
                    >
                        Open page
                    </Button>
                </div>
            </section>
            <div className="grid min-w-0 gap-4 @min-[48rem]/graph:grid-cols-2">
                {[
                    { title: "Links", list: linked },
                    { title: "Backlinks", list: incoming },
                ].map(({ title, list }) => (
                    <section
                        key={title}
                        className="min-w-0 overflow-clip rounded-xl border border-primary-700 bg-surface-card"
                    >
                        <div className="border-b border-primary-700 px-4 py-3 sm:px-5">
                            <SectionHeader
                                icon={title === "Links" ? Link2 : GitFork}
                                title={title}
                            />
                        </div>
                        {list.length > 0 ? (
                            <div className="divide-y divide-primary-700">
                                {list.map((entry) => (
                                    <KnowledgeRow
                                        prefix={"knowledge-graph-" + title}
                                        key={entry.id}
                                        entry={entry}
                                        selected={selected}
                                    />
                                ))}
                            </div>
                        ) : (
                            <div className="p-4 sm:p-5">
                                <EmptyState
                                    message={"No " + title.toLowerCase() + " yet."}
                                />
                            </div>
                        )}
                    </section>
                ))}
            </div>
        </div>
    );
}
