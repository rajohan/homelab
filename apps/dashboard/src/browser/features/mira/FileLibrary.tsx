import type { MiraFileCategory, MiraLibraryFile } from "@homelab/contracts/mira";
import {
    Button,
    buttonStyles,
    Card,
    ChoiceBar,
    ConfirmDialog,
    EmptyState,
    InfiniteScrollTrigger,
    listContinuation,
    LoadingState,
    QueryStatus,
    readFailed,
    Select,
} from "@homelab/ui";
import { keepPreviousData, useInfiniteQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { FolderOpen, ListChecks, MessageSquare, Paperclip } from "lucide-react";
import { useDeferredValue, useId, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { AttachmentPreview } from "./AttachmentPreview";
import { FileLibraryCard } from "./FileLibraryCard";
import { FileLibraryMenu } from "./FileLibraryMenu";
import { FileLibraryRail } from "./FileLibraryRail";
import { FileLibraryRow } from "./FileLibraryRow";
import { FileLibrarySelection } from "./FileLibrarySelection";
import { type FileLibraryView, FileLibraryViewSwitch } from "./FileLibraryViewSwitch";
import {
    deleteLibraryFiles,
    downloadFiles,
    fileCategories,
    fileChatLabel,
    type FileScope,
    scopeFilter,
    scopeTitle,
} from "./libraryFile";
import { useAgents } from "./useAgents";

const viewKey = "homelab.files.view";
const fileLayouts: Record<FileLibraryView, string> = {
    list: "divide-y divide-primary-700 overflow-hidden rounded-lg border border-primary-700 bg-surface-card",
    masonry: "columns-[9.5rem] gap-3",
    grid: "grid grid-cols-[repeat(auto-fill,minmax(min(100%,9.5rem),1fr))] gap-3",
};
function readView(): FileLibraryView {
    try {
        const saved = localStorage.getItem(viewKey);
        return saved === "masonry" || saved === "list" ? saved : "grid";
    } catch {
        return "grid";
    }
}

/**
 * Browse every stored file by source and type, without exposing storage paths: preview,
 * download, find a file's message, and delete one or many. In the composer's picker it
 * also attaches the chosen files to the message being written.
 * @returns The library with its source rail, type tabs, layouts and file viewer.
 */
export function FileLibrary({
    picker,
    onNavigate,
}: {
    /** Attach files to a message draft, which can carry `room` more. */
    readonly picker?:
        | {
              readonly room: number;
              readonly onAttach: (files: readonly MiraLibraryFile[]) => void;
          }
        | undefined;
    /** Called when the library leaves for a file's chat. */
    readonly onNavigate?: (() => void) | undefined;
}) {
    const prefix = useId();
    const [scope, setScope] = useState<FileScope>("all");
    const [category, setCategory] = useState<MiraFileCategory | "all">("all");
    const [search, setSearch] = useState("");
    const [view, setView] = useState(readView);
    const triggerId = (file: MiraLibraryFile) => prefix + "-" + view + "-" + file.id;
    // The composer's picker starts selecting: a click there chooses a file to attach.
    const [selecting, setSelecting] = useState(Boolean(picker));
    const [selected, setSelected] = useState<readonly MiraLibraryFile[]>([]);
    const [opened, setOpened] = useState<string>();
    const [deleting, setDeleting] = useState<readonly MiraLibraryFile[]>();
    const filter = {
        search: useDeferredValue(search).trim(),
        ...scopeFilter(scope),
        ...(category === "all" ? {} : { category }),
    };
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "files", filter],
        initialPageParam: undefined as string | undefined,
        queryFn: ({ pageParam, signal }) =>
            api.mira.files.list.query(
                { ...filter, ...(pageParam ? { before: pageParam } : {}) },
                { signal }
            ),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        placeholderData: keepPreviousData,
    });
    const remove = useOperation(
        (files: readonly MiraLibraryFile[], signal: AbortSignal) =>
            deleteLibraryFiles(
                files.map((file) => file.id),
                signal
            )
    );
    const agents = useAgents().data;
    const rows = query.data?.pages.flatMap((page) => page.rows) ?? [];
    const selectedIds = new Set(selected.map((file) => file.id));
    const counts = query.data?.pages[0]?.counts ?? undefined;
    const total = counts?.types[category] ?? rows.length;
    const index = rows.findIndex((file) => file.id === opened);
    const current = rows[index];
    function changeView(next: FileLibraryView) {
        setView(next);
        try {
            localStorage.setItem(viewKey, next);
        } catch {
            /* The layout still changes when browser storage is unavailable. */
        }
    }
    function changeScope(next: FileScope) {
        setScope(next);
        setOpened(undefined);
    }
    function toggle(file: MiraLibraryFile) {
        setSelected((files) =>
            files.some((entry) => entry.id === file.id)
                ? files.filter((entry) => entry.id !== file.id)
                : [...files, file]
        );
    }
    function stopSelecting() {
        setSelecting(false);
        setSelected([]);
    }
    async function openNext() {
        const next = rows[index + 1];
        if (next) {
            setOpened(next.id);
            return;
        }
        const loaded = await query.fetchNextPage({ cancelRefetch: false });
        const refreshed = loaded.data?.pages.flatMap((page) => page.rows) ?? [];
        const anchor = refreshed.findIndex((file) => file.id === opened);
        if (anchor === -1) return;
        const following = refreshed[anchor + 1];
        // Closing or stepping back during the request cancels navigation.
        if (following) setOpened((id) => (id === opened ? following.id : id));
    }
    const atEnd = index === rows.length - 1;
    const nextError = atEnd && query.isFetchNextPageError ? query.error : null;
    const hasNext = !atEnd || (query.hasNextPage && !query.isPlaceholderData);
    // A full draft cannot accept individual files either.
    const attach = picker && picker.room > 0 ? picker.onAttach : undefined;
    const menu = (file: MiraLibraryFile) => (
        <FileLibraryMenu
            file={file}
            triggerClassName={
                view === "list"
                    ? undefined
                    : // Keep the corner control clear of the icon with a 44px hit area.
                      "relative size-8 min-h-0 after:absolute after:-inset-1.5 sm:min-h-0"
            }
            onOpen={() => setOpened(file.id)}
            onAttach={attach ? () => attach([file]) : undefined}
            onDelete={() => setDeleting([file])}
            onNavigate={onNavigate}
        />
    );
    const activate = (file: MiraLibraryFile) =>
        selecting ? toggle(file) : setOpened(file.id);
    const searching = filter.search.length > 0;
    if (
        !picker &&
        !selecting &&
        !opened &&
        !deleting &&
        scope === "all" &&
        category === "all" &&
        !search &&
        !searching
    ) {
        if (query.isPending && !readFailed(query))
            return <LoadingState label="Loading files…" />;
        if (
            query.isSuccess &&
            !query.isPlaceholderData &&
            !query.hasNextPage &&
            total === 0 &&
            rows.length === 0
        )
            return (
                <EmptyState
                    icon={FolderOpen}
                    title="No files yet"
                    description="Files you attach in chat and files created by agents appear here."
                    action={
                        <Link
                            to="/mira"
                            className={buttonStyles({ variant: "secondary" })}
                        >
                            <MessageSquare size={16} aria-hidden="true" />
                            Open chat
                        </Link>
                    }
                />
            );
    }
    let emptyDescription = "Files you upload or that agents make appear here.";
    if (searching) emptyDescription = "No file name contains that text.";
    else if (scope !== "all" || category !== "all")
        emptyDescription = "Nothing here yet. Try another source or type.";
    const changeCategory = (next: MiraFileCategory | "all") => {
        setCategory(next);
        setOpened(undefined);
    };
    const categories = fileCategories.map((entry) => ({
        value: entry.value,
        label: entry.label,
        ...(counts ? { count: counts.types[entry.value] } : {}),
    }));
    // The types as a select, for the widths where the bar does not fit on the controls' line.
    const typeSelect = (
        <Select
            label="File type"
            className="h-auto [&>span]:wrap-anywhere [&>span]:whitespace-normal"
            value={category}
            onChange={changeCategory}
            options={categories.map((entry) => {
                // Distinguish the file type from the "All files" source.
                const label = entry.value === "all" ? "All types" : entry.label;
                return {
                    value: entry.value,
                    label:
                        entry.count === undefined ? label : `${label} · ${entry.count}`,
                };
            })}
        />
    );
    // The page sets the rail and the files on cards; the composer's picker is their surface.
    const Surface = picker ? "div" : Card;
    return (
        <div className="@container/library">
            <div className="grid gap-4 @4xl/library:grid-cols-[15rem_minmax(0,1fr)] @4xl/library:gap-6">
                <Surface
                    className={`@4xl/library:sticky @4xl/library:self-start ${picker ? "@4xl/library:top-0" : "@4xl/library:top-20 @4xl/library:p-3"}`}
                >
                    <FileLibraryRail
                        scope={scope}
                        category={category}
                        onCategory={changeCategory}
                        layout={view}
                        onLayout={changeView}
                        onScope={changeScope}
                        search={search}
                        onSearch={(value) => {
                            setSearch(value);
                            setOpened(undefined);
                        }}
                        counts={counts}
                        profiles={agents}
                    >
                        {typeSelect}
                    </FileLibraryRail>
                </Surface>
                <Surface className="min-w-0 space-y-4">
                    <h2 className="sr-only">{scopeTitle(scope, counts, agents)}</h2>
                    {/* The rail names the source and its count, so the row holds only
                        controls. The types are a bar where it fits on this line, a select
                        here where the rail stands beside the files, and below that a
                        select in the rail. */}
                    <div
                        className={`flex flex-wrap items-center justify-between gap-3 ${rows.length === 0 && !selecting ? "@max-4xl/library:hidden" : ""}`}
                    >
                        <div className="hidden w-56 @4xl/library:block @7xl/library:hidden">
                            {typeSelect}
                        </div>
                        <div className="hidden min-w-0 @7xl/library:block">
                            <ChoiceBar
                                label="File type"
                                value={category}
                                onChange={changeCategory}
                                options={categories}
                            />
                        </div>
                        {(rows.length > 0 || selecting) && (
                            <div className="flex w-full min-w-0 flex-wrap items-center justify-between gap-2 @4xl/library:ml-auto @4xl/library:w-auto">
                                <FileLibraryViewSwitch
                                    value={view}
                                    onChange={changeView}
                                />
                                {/* Select stands as tall as the layout switch beside it. */}
                                {!selecting && (
                                    <Button
                                        icon={ListChecks}
                                        variant="secondary"
                                        size="sm"
                                        className="min-h-9.5 sm:min-h-9.5 pointer-coarse:min-h-12.5"
                                        onClick={() => {
                                            setOpened(undefined);
                                            setSelecting(true);
                                        }}
                                    >
                                        Select
                                    </Button>
                                )}
                            </div>
                        )}
                    </div>
                    {selecting && (
                        <FileLibrarySelection
                            count={selected.length}
                            room={picker?.room}
                            onAttach={
                                picker ? () => picker.onAttach(selected) : undefined
                            }
                            onDownload={() => downloadFiles(selected)}
                            onDelete={() => setDeleting(selected)}
                            onCancel={stopSelecting}
                        />
                    )}
                    {scope === "work" && rows.length > 0 && (
                        <p className="text-sm text-primary-300">
                            Run and job files outside chat messages. Checks and reviews
                            may still need them.
                        </p>
                    )}
                    {!query.isFetchNextPageError && (
                        <QueryStatus query={query} label="Loading files…" />
                    )}
                    {query.isSuccess && rows.length === 0 && (
                        <EmptyState
                            icon={FolderOpen}
                            title={searching ? "No matching files" : "No files"}
                            description={emptyDescription}
                        />
                    )}
                    {rows.length > 0 && (
                        <ul
                            aria-label="Files"
                            aria-busy={query.isPlaceholderData || undefined}
                            className={fileLayouts[view]}
                        >
                            {rows.map((file) => {
                                const item = {
                                    file,
                                    triggerId: triggerId(file),
                                    selecting,
                                    selected: selecting
                                        ? selectedIds.has(file.id)
                                        : opened === file.id,
                                    onActivate: () => activate(file),
                                    menu: menu(file),
                                };
                                return view === "list" ? (
                                    <FileLibraryRow key={file.id} {...item} />
                                ) : (
                                    <FileLibraryCard
                                        key={file.id}
                                        {...item}
                                        masonry={view === "masonry"}
                                    />
                                );
                            })}
                        </ul>
                    )}
                    {(!current || !nextError) && (
                        <InfiniteScrollTrigger
                            itemCount={rows.length}
                            {...listContinuation(query, "Loading more files…", "next")}
                        />
                    )}
                </Surface>
            </div>
            {current && !deleting && (
                <AttachmentPreview
                    file={current}
                    onClose={() => setOpened(undefined)}
                    navigation={{
                        triggerId: selecting ? undefined : triggerId(current),
                        position: `${index + 1} of ${Math.max(total, rows.length)}`,
                        onPrevious:
                            index > 0 ? () => setOpened(rows[index - 1]?.id) : undefined,
                        onNext: hasNext ? () => void openNext() : undefined,
                        nextPending: atEnd && query.isFetchingNextPage,
                        nextError,
                    }}
                    actions={
                        <>
                            {current.conversation && (
                                <Link
                                    to="/mira/$conversationId"
                                    params={{ conversationId: current.conversation.id }}
                                    search={
                                        current.conversation.messageId
                                            ? { message: current.conversation.messageId }
                                            : {}
                                    }
                                    onClick={onNavigate}
                                    className={buttonStyles({
                                        variant: "secondary",
                                        fullWidth: true,
                                    })}
                                >
                                    <MessageSquare size={16} aria-hidden="true" />
                                    {fileChatLabel(current.conversation)}
                                </Link>
                            )}
                            {attach && (
                                <Button
                                    icon={Paperclip}
                                    fullWidth
                                    onClick={() => attach([current])}
                                >
                                    Attach
                                </Button>
                            )}
                        </>
                    }
                />
            )}
            {deleting && (
                <ConfirmDialog
                    title={
                        deleting.length === 1
                            ? "Delete file"
                            : `Delete ${deleting.length} files`
                    }
                    description={
                        deleting.length === 1
                            ? "Remove the stored file. Messages that referenced it will show that it is unavailable. Content already shared in a conversation remains in that conversation until it is deleted."
                            : "Remove these stored files. Messages that referenced them will show that they are unavailable. Content already shared in a conversation remains in that conversation until it is deleted."
                    }
                    confirmLabel={deleting.length === 1 ? "Delete file" : "Delete files"}
                    onClose={() => setDeleting(undefined)}
                    onConfirm={async () => {
                        await remove.mutateAsync(deleting);
                        setSelected((files) =>
                            files.filter(
                                (file) => !deleting.some((entry) => entry.id === file.id)
                            )
                        );
                        setDeleting(undefined);
                    }}
                />
            )}
        </div>
    );
}
