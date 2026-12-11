import type { MiraFileCategory, MiraLibraryFile } from "@homelab/contracts/mira";
import {
    Button,
    buttonStyles,
    Card,
    ChoiceBar,
    ConfirmDialog,
    EmptyState,
    ErrorNotice,
    InfiniteScrollTrigger,
    LoadingState,
    Select,
} from "@homelab/ui";
import { keepPreviousData, useInfiniteQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { FolderOpen, ListChecks, MessageSquare, Paperclip } from "lucide-react";
import { type RefObject, useDeferredValue, useState } from "react";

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
    type FileScope,
    scopeCount,
    scopeFilter,
    scopeTitle,
} from "./libraryFile";
import { useAgents } from "./useAgents";

const viewKey = "homelab.files.view";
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
    scrollRef,
    picker,
    onNavigate,
}: {
    /** The scrolling element that holds the library, when it is not the page. */
    readonly scrollRef?: RefObject<HTMLElement | null>;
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
    const [scope, setScope] = useState<FileScope>("all");
    const [category, setCategory] = useState<MiraFileCategory | "all">("all");
    const [search, setSearch] = useState("");
    const [view, setView] = useState(readView);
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
        const loaded = await query.fetchNextPage();
        const following = loaded.data?.pages.flatMap((page) => page.rows)[index + 1];
        if (following) setOpened(following.id);
    }
    const hasNext = index !== -1 && (index < rows.length - 1 || query.hasNextPage);
    // A message carries at most 8 files; a full draft offers no single-file Attach.
    const attach = picker && picker.room > 0 ? picker.onAttach : undefined;
    const menu = (file: MiraLibraryFile) => (
        <FileLibraryMenu
            file={file}
            onOpen={() => setOpened(file.id)}
            onAttach={attach ? () => attach([file]) : undefined}
            onDelete={() => setDeleting([file])}
            onNavigate={onNavigate}
        />
    );
    const activate = (file: MiraLibraryFile) =>
        selecting ? toggle(file) : setOpened(file.id);
    const searching = filter.search.length > 0;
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
    // The page sets the rail and the files on cards; the composer's dialog is their surface.
    const Surface = picker ? "div" : Card;
    return (
        <div className="@container/library">
            <div className="grid gap-4 @4xl/library:grid-cols-[15rem_minmax(0,1fr)] @4xl/library:gap-6">
                <Surface
                    className={`@4xl/library:sticky @4xl/library:self-start ${scrollRef ? "@4xl/library:top-0" : "@4xl/library:top-20"} ${picker ? "" : "@4xl/library:p-3"}`}
                >
                    <FileLibraryRail
                        scope={scope}
                        onScope={changeScope}
                        search={search}
                        onSearch={setSearch}
                        counts={counts}
                    >
                        <Select
                            label="File type"
                            value={category}
                            onChange={changeCategory}
                            options={categories.map((entry) => {
                                // Beside the source select, plain "All" would read as all files.
                                const label =
                                    entry.value === "all" ? "All types" : entry.label;
                                return {
                                    value: entry.value,
                                    label:
                                        entry.count === undefined
                                            ? label
                                            : `${label} · ${entry.count}`,
                                };
                            })}
                        />
                    </FileLibraryRail>
                </Surface>
                <Surface className="min-w-0 space-y-4">
                    <div className="flex flex-wrap items-center justify-between gap-3">
                        <h2 className="min-w-0 truncate text-xl font-semibold tracking-tight text-primary-50">
                            {scopeTitle(scope, counts, agents)}
                            {counts && (
                                <span className="ml-2 text-base font-normal text-primary-400 tabular-nums">
                                    {scopeCount(scope, counts)}
                                </span>
                            )}
                        </h2>
                        <div className="flex items-center gap-2">
                            <FileLibraryViewSwitch value={view} onChange={changeView} />
                            {/* Select stands as tall as the layout switch beside it. */}
                            {!selecting && (
                                <Button
                                    icon={ListChecks}
                                    variant="secondary"
                                    size="sm"
                                    className="min-h-9.5 sm:min-h-9.5 pointer-coarse:min-h-12.5"
                                    onClick={() => setSelecting(true)}
                                >
                                    Select
                                </Button>
                            )}
                        </div>
                    </div>
                    <div className="hidden @2xl/library:block">
                        <ChoiceBar
                            label="File type"
                            value={category}
                            onChange={changeCategory}
                            options={categories}
                        />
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
                    {query.isPending && <LoadingState label="Loading files…" />}
                    {query.isError && !query.data && <ErrorNotice error={query.error} />}
                    {query.data && rows.length === 0 && (
                        <EmptyState
                            icon={FolderOpen}
                            title={searching ? "No matching files" : "No files"}
                            description={emptyDescription}
                        />
                    )}
                    {rows.length > 0 && view === "list" && (
                        <ul
                            aria-label="Files"
                            aria-busy={query.isPlaceholderData || undefined}
                            className="divide-y divide-primary-700 overflow-hidden rounded-lg border border-primary-700 bg-surface-card"
                        >
                            {rows.map((file) => (
                                <FileLibraryRow
                                    key={file.id}
                                    file={file}
                                    selecting={selecting}
                                    selected={selected.some(
                                        (entry) => entry.id === file.id
                                    )}
                                    onActivate={() => activate(file)}
                                    menu={menu(file)}
                                />
                            ))}
                        </ul>
                    )}
                    {rows.length > 0 && view !== "list" && (
                        <ul
                            aria-label="Files"
                            aria-busy={query.isPlaceholderData || undefined}
                            className={
                                view === "masonry"
                                    ? "columns-[9.5rem] gap-3"
                                    : "grid grid-cols-[repeat(auto-fill,minmax(9.5rem,1fr))] gap-3"
                            }
                        >
                            {rows.map((file) => (
                                <FileLibraryCard
                                    key={file.id}
                                    file={file}
                                    masonry={view === "masonry"}
                                    selecting={selecting}
                                    selected={selected.some(
                                        (entry) => entry.id === file.id
                                    )}
                                    onActivate={() => activate(file)}
                                    menu={menu(file)}
                                />
                            ))}
                        </ul>
                    )}
                    <InfiniteScrollTrigger
                        {...(scrollRef ? { rootRef: scrollRef } : {})}
                        itemCount={rows.length}
                        hasMore={query.hasNextPage}
                        loading={query.isFetchingNextPage}
                        refreshing={query.isRefetching}
                        error={query.isError && query.data ? query.error : undefined}
                        onLoadMore={() =>
                            void (query.isRefetchError
                                ? query.refetch()
                                : query.fetchNextPage())
                        }
                    />
                </Surface>
            </div>
            {current && !deleting && (
                <AttachmentPreview
                    file={current}
                    onClose={() => setOpened(undefined)}
                    navigation={{
                        position: `${index + 1} of ${Math.max(total, rows.length)}`,
                        onPrevious:
                            index > 0 ? () => setOpened(rows[index - 1]?.id) : undefined,
                        onNext: hasNext ? () => void openNext() : undefined,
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
                                    Show in chat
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
