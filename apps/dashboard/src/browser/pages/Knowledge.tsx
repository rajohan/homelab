import {
    Button,
    DropdownMenu,
    Notice,
    PageHeader,
    QueryStatus,
    SectionViews,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { BookOpen, Brain, FilePlus2, Import } from "lucide-react";
import { useState } from "react";
import * as v from "valibot";

import { KnowledgeDetail } from "../features/knowledge/KnowledgeDetail";
import { KnowledgeEditor } from "../features/knowledge/KnowledgeEditor";
import { KnowledgeGraph } from "../features/knowledge/KnowledgeGraph";
import { KnowledgeHome } from "../features/knowledge/KnowledgeHome";
import { KnowledgeImport } from "../features/knowledge/KnowledgeImport";
import { type Filter, KnowledgeShelf } from "../features/knowledge/KnowledgeShelf";
import {
    indexLibrary,
    type Kind,
    libraryQuery,
    type Review,
    reviewReason,
    sections,
    type View,
} from "../features/knowledge/library";
import { knowledgeLocation } from "../features/knowledge/location";
import { MemoryEditor } from "../features/mira/MemoryEditor";
import { MemoryLibrary } from "../features/mira/MemoryLibrary";
import {
    useInspectorRoute,
    useInspectorSelection,
} from "../layout/useInspectorSelection";
import { useLinkedDialogFocus } from "../layout/useLinkedDialogFocus";

type Panel = "create" | "import" | "memory" | "manage";

/** Connect the wiki, release manuals and existing Memory without duplicating their contents.
 * @returns A shared catalogue, review queue, graph and deep-linked detail.
 */
export function Knowledge() {
    const {
        page: selected,
        manual,
        history,
        archived,
    } = v.parse(knowledgeLocation, useSearch({ from: "/knowledge" }));
    const navigate = useNavigate({ from: "/knowledge" });
    const [panel, show] = useInspectorSelection<Panel>();
    const [filter, setFilter] = useState<Filter>(archived ? "archive" : "all");
    const [visits, setVisits] = useState<Partial<Record<View, number>>>({});
    const active = useQuery(libraryQuery());
    const archive = useQuery({
        ...libraryQuery(true),
        enabled: filter === "archive" || !!archived,
    });
    const entries = active.data ?? [];
    const index = indexLibrary(entries);
    // Other repositories link to a manual by name. Page IDs belong to one installation.
    const page =
        selected ??
        (manual
            ? entries.find((entry) => entry.origin === "docs/" + manual + ".md")?.id
            : undefined);
    const review = new Map<string, Review>();
    for (const entry of entries) {
        const reason = reviewReason(entry, index);
        if (reason) review.set(entry.id, reason);
    }
    function select(id?: string, versions = false, inArchive = false) {
        void navigate({
            to: "/knowledge",
            search: {
                ...(id && { page: id }),
                ...(versions && { history: true as const }),
                ...(inArchive && { archived: true as const }),
            },
            hash: true,
            replace: !id || id === page,
            resetScroll: false,
            hashScrollIntoView: false,
        });
    }
    useInspectorRoute(page, () => select());
    const activeSection = globalThis.location.hash.slice(1) || "overview";
    const trigger = ["overview", "graph"].includes(activeSection)
        ? undefined
        : "knowledge-" + activeSection;
    useLinkedDialogFocus(page, trigger);
    function open(view: View, kind?: Kind) {
        if (view === "library") setFilter(kind ?? "all");
        // Section tabs preserve their filters. An explicit Overview shortcut
        // must open the requested collection even after a different search.
        setVisits((before) => ({ ...before, [view]: (before[view] ?? 0) + 1 }));
        globalThis.location.hash = view;
    }
    function close() {
        show(undefined);
    }
    function content(view: View) {
        const hidden = view === "library" && filter === "archive";
        if (!active.data) return null;
        if (view === "overview")
            return (
                <KnowledgeHome
                    entries={entries}
                    selected={page}
                    review={review}
                    open={open}
                />
            );
        if (view === "graph")
            return (
                <KnowledgeGraph
                    entries={entries}
                    selected={page}
                    index={index}
                    pick={select}
                />
            );
        return (
            <>
                {hidden && (
                    <div className="mx-4 empty:hidden">
                        <QueryStatus query={archive} label="Loading archive…" />
                    </div>
                )}
                {(!hidden || archive.data) && (
                    <KnowledgeShelf
                        key={visits[view]}
                        view={view}
                        entries={hidden ? (archive.data ?? []) : entries}
                        selected={page}
                        review={review}
                        filter={filter}
                        onFilter={setFilter}
                        onMemory={() => show("manage")}
                    />
                )}
            </>
        );
    }
    const missingGuide = manual && !page && (
        <Notice tone="warning">
            This guide is not available in the current library.
        </Notice>
    );
    return (
        <>
            <PageHeader
                title="Knowledge"
                icon={BookOpen}
                actions={
                    <div className="flex items-center gap-1.5">
                        <Button
                            size="sm"
                            icon={FilePlus2}
                            aria-label="New page"
                            title="New page"
                            className="@max-[21rem]/page-header:size-11 @max-[21rem]/page-header:p-0"
                            onClick={() => show("create")}
                        >
                            <span className="@max-[21rem]/page-header:hidden">
                                New page
                            </span>
                        </Button>
                        <DropdownMenu
                            label="More knowledge actions"
                            actions={[
                                {
                                    id: "memory",
                                    label: "New memory",
                                    icon: Brain,
                                    onSelect: () => show("memory"),
                                },
                                {
                                    id: "import",
                                    label: "Import pages",
                                    icon: Import,
                                    onSelect: () => show("import"),
                                },
                            ]}
                        />
                    </div>
                }
            />
            <SectionViews
                label="Knowledge views"
                notice={
                    active.isPending || active.isError ? (
                        <QueryStatus query={active} label="Loading knowledge…" />
                    ) : (
                        missingGuide
                    )
                }
                sections={(Object.keys(sections) as View[]).map((view) => ({
                    id: view,
                    label: sections[view],
                    list: view !== "overview" && view !== "graph",
                    content: content(view),
                }))}
            />
            {panel === "create" && (
                <KnowledgeEditor
                    entries={entries}
                    kind={filter === "all" || filter === "archive" ? "wiki" : filter}
                    onClose={close}
                    onSaved={select}
                />
            )}
            {panel === "memory" && <MemoryEditor onClose={close} />}
            {panel === "manage" && <MemoryLibrary onClose={close} />}
            {panel === "import" && (
                <KnowledgeImport entries={entries} onClose={close} onSaved={select} />
            )}
            {page && !panel && (
                <KnowledgeDetail
                    key={page}
                    id={page}
                    trigger={trigger && trigger + "-" + page}
                    entry={
                        index.byId.get(page) ??
                        archive.data?.find((item) => item.id === page)
                    }
                    archived={
                        !!archived ||
                        (!index.byId.has(page) &&
                            !!archive.data?.some((item) => item.id === page))
                    }
                    entries={entries}
                    index={index}
                    history={!!history}
                    select={select}
                    onClose={() => select()}
                />
            )}
        </>
    );
}
