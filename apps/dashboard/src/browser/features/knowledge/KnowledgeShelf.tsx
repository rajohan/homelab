import {
    Button,
    EmptyState,
    QueryStatus,
    ScrollList,
    SearchInput,
    Select,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import {
    Archive,
    BookOpen,
    Brain,
    CheckCheck,
    FilterX,
    History,
    Layers3,
    Search,
    Sparkles,
    Trash2,
} from "lucide-react";
import { useEffect, useState } from "react";

import { KnowledgeRow } from "./KnowledgeRow";
import {
    baseKey,
    categories,
    type Entry,
    type Kind,
    kinds,
    knowledge,
    type Review,
    type View,
} from "./library";

export type Filter = Kind | "all" | "archive";
const options = [
    { value: "all", label: "All pages" },
    ...categories.map((value) => ({ value, label: kinds[value][0] })),
    { value: "archive", label: "Archive" },
] as const;
const empty = {
    library: [BookOpen, "No pages yet"],
    review: [CheckCheck, "No pending decisions or conflicts"],
    checks: [CheckCheck, "No library checks pending"],
    archive: [Archive, "Archive is empty"],
    history: [History, "No previous versions"],
    memory: [Brain, "No saved memories yet"],
} as const;

/** Filter metadata locally and merge exact title matches with ranked passages.
 * @param props - Owner catalogue, current view and actions shared with the page header.
 * @returns A searchable virtualized collection with a single scroll surface.
 */
export function KnowledgeShelf({
    view,
    entries,
    selected,
    review,
    filter,
    onFilter,
    onMemory,
}: {
    readonly view: Exclude<View, "overview" | "graph">;
    readonly entries: Entry[];
    readonly selected: string | undefined;
    readonly review: Map<string, Review>;
    readonly filter: Filter;
    readonly onFilter: (value: Filter) => void;
    readonly onMemory: () => void;
}) {
    const [text, setText] = useState("");
    const [area, setArea] = useState("");
    const attention = [...review.values()].filter(
        (item) => item.group === "operator"
    ).length;
    const [group, setGroup] = useState<Review["group"]>(
        attention > 0 || review.size === 0 ? "operator" : "library"
    );
    const [query, setQuery] = useState("");
    const [semantic, setSemantic] = useState(false);
    const search = text.trim();
    useEffect(() => {
        const timer = globalThis.setTimeout(() => setQuery(search), 320);
        return () => globalThis.clearTimeout(timer);
    }, [search]);
    const library = view === "library";
    const memory = view === "memory";
    const archived = library && filter === "archive";
    const result = useQuery({
        queryKey: [...baseKey, "search", query, semantic],
        queryFn: ({ signal }) => knowledge.lookup.query({ query, semantic }, { signal }),
        enabled: !!query && !archived,
        staleTime: 60_000,
        retry: false,
        refetchOnWindowFocus: false,
    });
    const hits = search === query && !archived ? (result.data?.rows ?? []) : [];
    const excerpt = new Map(hits.map((hit) => [hit.id, hit]));
    const positions = new Map(hits.map((hit, i) => [hit.id, i]));
    const candidates = entries.filter((page) => {
        if (view === "review") return review.get(page.id)?.group === group;
        if (view === "history") return page.hasHistory;
        if (memory) return !page.kind;
        return filter === "all" || archived || filter === page.kind;
    });
    const choices = [
        ...new Set(candidates.flatMap((page) => (page.area ? [page.area] : []))),
    ].toSorted();
    const selectedArea = choices.includes(area) ? area : "";
    const rows = candidates.filter(
        (page) =>
            (!selectedArea || page.area === selectedArea) &&
            (!search ||
                excerpt.has(page.id) ||
                page.title.toLowerCase().includes(search.toLowerCase()))
    );
    if (search)
        rows.sort((a, b) => (positions.get(a.id) ?? -1) - (positions.get(b.id) ?? -1));
    const waiting = search && !archived && (search !== query || result.isLoading);
    const paired = library
        ? "@max-[24rem]/knowledge:col-span-2"
        : "@max-[28rem]/knowledge:col-span-2";
    const section = view === "review" && group === "library" ? "checks" : view;
    const [Icon, title] = empty[archived ? "archive" : section];
    return (
        <div className="@container/knowledge min-w-0">
            <div className="grid min-w-0 grid-cols-2 gap-2 border-b border-primary-700 px-4 py-3 sm:px-5 @min-[42rem]/knowledge:flex">
                <div className="col-span-2 flex min-w-0 flex-1 items-center gap-2">
                    <SearchInput
                        className="min-w-0 flex-1"
                        label="Search knowledge"
                        placeholder={archived ? "Search archive" : "Search"}
                        value={text}
                        maxLength={160}
                        onChange={setText}
                    />
                    {!archived && (
                        <Button
                            icon={Sparkles}
                            size="field"
                            variant={semantic ? "primary" : "secondary"}
                            aria-pressed={semantic}
                            aria-label="Search by meaning"
                            title="Search by meaning using the configured embedding service"
                            onClick={() => setSemantic(!semantic)}
                        />
                    )}
                </div>
                {library && (
                    <Select<Filter>
                        label="Collection"
                        icon={Layers3}
                        compact
                        className={choices.length < 2 ? "col-span-2" : paired}
                        value={filter}
                        options={options}
                        onChange={(next) => {
                            onFilter(next);
                            setArea("");
                        }}
                    />
                )}
                {view === "review" && (
                    <Select<Review["group"]>
                        label="Review"
                        compact
                        className={choices.length < 2 ? "col-span-2" : paired}
                        value={group}
                        options={[
                            { value: "operator", label: `Your review (${attention})` },
                            {
                                value: "library",
                                label: `Library checks (${review.size - attention})`,
                            },
                        ]}
                        onChange={(next) => {
                            setGroup(next);
                            setArea("");
                        }}
                    />
                )}
                {choices.length > 1 && (
                    <Select
                        label="Area"
                        compact
                        className={library || view === "review" ? paired : "col-span-2"}
                        value={selectedArea}
                        options={[
                            { value: "", label: "All areas" },
                            ...choices.map((option) => ({
                                value: option,
                                label: option,
                            })),
                        ]}
                        onChange={setArea}
                    />
                )}
                {memory && (
                    <Button
                        variant="secondary"
                        size="field"
                        icon={Trash2}
                        onClick={onMemory}
                        className="col-span-2"
                    >
                        Manage memories
                    </Button>
                )}
            </div>
            <div className="space-y-3 p-4 empty:hidden sm:p-5">
                {search && !archived && query === search && (
                    <QueryStatus query={result} label="Searching knowledge…" />
                )}
                {rows.length === 0 && !waiting && !result.isError && (
                    <EmptyState
                        icon={search ? Search : Icon}
                        title={search ? "No matches" : title}
                        action={
                            (search || selectedArea) && (
                                <Button
                                    icon={FilterX}
                                    size="sm"
                                    variant="secondary"
                                    onClick={() => {
                                        setText("");
                                        setArea("");
                                    }}
                                >
                                    Clear filters
                                </Button>
                            )
                        }
                    />
                )}
            </div>
            <ScrollList
                label={view + " entries"}
                rows={rows}
                getKey={(page) => page.id}
                triggerPrefix={"knowledge-" + view}
                framed
                className="rounded-none border-0 bg-transparent"
                renderItem={(entry) => (
                    <KnowledgeRow
                        prefix={"knowledge-" + view}
                        entry={entry}
                        selected={selected}
                        history={view === "history"}
                        archived={archived}
                        excerpt={excerpt.get(entry.id)?.excerpt}
                        line={
                            excerpt.get(entry.id)?.version === entry.version
                                ? excerpt.get(entry.id)?.line
                                : undefined
                        }
                        reason={view === "review" ? review.get(entry.id) : undefined}
                    />
                )}
            />
        </div>
    );
}
