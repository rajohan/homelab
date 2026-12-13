import type { MiraMemory } from "@homelab/contracts/mira";
import {
    Button,
    Card,
    ConfirmDialog,
    DropdownMenu,
    EmptyState,
    ErrorNotice,
    InfiniteScrollTrigger,
    LoadingState,
    Markdown,
    Modal,
    Notice,
    SearchInput,
    SectionHeader,
    Switch,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Brain, Pencil, Plus, RotateCcw, Trash2 } from "lucide-react";
import { useDeferredValue, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { MemoryEditor } from "./MemoryEditor";

// A restored row disappears. Keep keyboard navigation inside the library.
function focusConfirmation(element: HTMLDivElement | null) {
    if (element && document.activeElement === document.body) element.focus();
}

/**
 * Inspect, search and manage the explicit memory available to Mira's tools.
 * @returns A bounded library that preserves audit history when memory content is removed.
 */
export function MemoryLibrary({ onClose }: { readonly onClose: () => void }) {
    const [search, setSearch] = useState("");
    const [deleted, setDeleted] = useState(false);
    const [editing, setEditing] = useState<MiraMemory | "new">();
    const [deleting, setDeleting] = useState<MiraMemory>();
    const filter = useDeferredValue(search).trim();
    const emptyMessage = deleted ? "No deleted memories." : "No saved memories yet.";
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "memory", filter, deleted],
        initialPageParam: undefined as string | undefined,
        queryFn: ({ pageParam, signal }) =>
            api.mira.memory.list.query(
                {
                    search: filter,
                    deleted,
                    ...(pageParam ? { before: pageParam } : {}),
                },
                { signal }
            ),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
    });
    const remove = useOperation((memory: MiraMemory) =>
        api.mira.memory.delete.mutate({ id: memory.id, version: memory.version })
    );
    const restore = useOperation(({ id, version }: Pick<MiraMemory, "id" | "version">) =>
        api.mira.memory.restore.mutate({ id, version })
    );
    return (
        <Modal title="Memory" onClose={onClose} size="wide">
            <div className="space-y-4">
                <SectionHeader
                    title={deleted ? "Deleted memories" : "Remembered context"}
                    icon={Brain}
                    actions={
                        !deleted && (
                            <Button onClick={() => setEditing("new")}>
                                <Plus size={16} aria-hidden="true" />
                                New memory
                            </Button>
                        )
                    }
                />
                <SearchInput
                    label="Search memory"
                    placeholder="Search memory"
                    maxLength={160}
                    value={search}
                    onChange={setSearch}
                />
                <Switch
                    label="Show deleted"
                    description="A deleted memory can be restored for 30 days."
                    checked={deleted}
                    onChange={(value) => {
                        setDeleted(value);
                        if (!restore.isPending) restore.reset();
                    }}
                />
                {deleted && restore.isSuccess && (
                    <div
                        tabIndex={-1}
                        ref={focusConfirmation}
                        className="rounded-lg focus-visible:outline-2 focus-visible:outline-accent-300"
                    >
                        <Notice tone="positive">Memory restored.</Notice>
                    </div>
                )}
                {query.isPending && <LoadingState label="Loading memory…" />}
                {query.data?.pages
                    .flatMap((page) => page.rows)
                    .map((memory) => {
                        const selected =
                            restore.variables?.id === memory.id &&
                            restore.variables.version === memory.version;
                        return (
                            <Card key={memory.id} className="space-y-3">
                                <SectionHeader
                                    title={memory.title}
                                    icon={Brain}
                                    compactActions={!memory.deletedAt}
                                    actions={
                                        memory.deletedAt ? (
                                            <Button
                                                icon={RotateCcw}
                                                variant="secondary"
                                                busy={selected && restore.isPending}
                                                disabled={
                                                    selected
                                                        ? restore.isSuccess
                                                        : restore.isPending
                                                }
                                                onClick={() =>
                                                    restore.mutate({
                                                        id: memory.id,
                                                        version: memory.version,
                                                    })
                                                }
                                            >
                                                Restore
                                            </Button>
                                        ) : (
                                            <DropdownMenu
                                                label={`Actions for ${memory.title}`}
                                                actions={[
                                                    {
                                                        id: "edit",
                                                        label: "Edit",
                                                        icon: Pencil,
                                                        onSelect: () =>
                                                            setEditing(memory),
                                                    },
                                                    {
                                                        id: "delete",
                                                        label: "Delete",
                                                        icon: Trash2,
                                                        danger: true,
                                                        onSelect: () =>
                                                            setDeleting(memory),
                                                    },
                                                ]}
                                            />
                                        )
                                    }
                                />
                                {selected && restore.isError && (
                                    <ErrorNotice error={restore.error} />
                                )}
                                <Markdown externalImages="ask">{memory.content}</Markdown>
                            </Card>
                        );
                    })}
                {!query.isError && query.data?.pages[0]?.rows.length === 0 && (
                    <EmptyState
                        message={filter ? "No matching memories." : emptyMessage}
                    />
                )}
                <InfiniteScrollTrigger
                    itemCount={query.data?.pages.length ?? 0}
                    hasMore={query.hasNextPage}
                    loading={query.isFetchingNextPage}
                    refreshing={query.isRefetching}
                    error={query.isError ? query.error : undefined}
                    onLoadMore={() =>
                        void (query.isRefetchError
                            ? query.refetch()
                            : query.fetchNextPage())
                    }
                />
            </div>
            {editing && (
                <MemoryEditor
                    memory={editing === "new" ? undefined : editing}
                    onClose={() => setEditing(undefined)}
                />
            )}
            {deleting && (
                <ConfirmDialog
                    title="Delete memory"
                    description="Remove this memory from Mira's tools. It can be restored for 30 days. Previous conversation messages remain in their own history."
                    confirmLabel="Delete memory"
                    onClose={() => setDeleting(undefined)}
                    onConfirm={async () => {
                        await remove.mutateAsync(deleting);
                        setDeleting(undefined);
                    }}
                />
            )}
        </Modal>
    );
}
