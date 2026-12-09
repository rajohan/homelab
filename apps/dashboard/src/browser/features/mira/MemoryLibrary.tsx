import type { MiraMemory } from "@homelab/contracts/mira";
import {
    Button,
    Card,
    ConfirmDialog,
    DropdownMenu,
    InfiniteScrollTrigger,
    LoadingState,
    Markdown,
    Modal,
    SearchInput,
    SectionHeader,
    Switch,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Brain, Pencil, Plus, RotateCcw, Trash2 } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { MemoryEditor } from "./MemoryEditor";

/**
 * Inspect, search and manage the explicit memory available to Mira's tools.
 * @returns A bounded library that preserves audit history when memory content is removed.
 */
export function MemoryLibrary({ onClose }: { readonly onClose: () => void }) {
    const [search, setSearch] = useState("");
    const [deleted, setDeleted] = useState(false);
    const [editing, setEditing] = useState<MiraMemory | "new">();
    const [deleting, setDeleting] = useState<MiraMemory>();
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "memory", search, deleted],
        initialPageParam: undefined as string | undefined,
        queryFn: ({ pageParam }) =>
            api.mira.memory.list.query({
                search,
                archived: false,
                deleted,
                ...(pageParam ? { before: pageParam } : {}),
            }),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
    });
    const remove = useOperation((memory: MiraMemory) =>
        api.mira.memory.delete.mutate({ id: memory.id, version: memory.version })
    );
    const restore = useOperation((memory: MiraMemory) =>
        api.mira.memory.restore.mutate({ id: memory.id, version: memory.version })
    );
    return (
        <Modal title="Mira memory" onClose={onClose} size="wide">
            <div className="space-y-4">
                <SectionHeader
                    title="Remembered context"
                    icon={Brain}
                    actions={
                        <Button onClick={() => setEditing("new")}>
                            <Plus size={16} aria-hidden="true" />
                            New memory
                        </Button>
                    }
                />
                <SearchInput label="Search memory" value={search} onChange={setSearch} />
                <Switch
                    label="Show deleted"
                    description="A deleted memory can be restored for 30 days."
                    checked={deleted}
                    onChange={setDeleted}
                />
                {query.isPending && <LoadingState label="Loading memory…" />}
                {query.data?.pages
                    .flatMap((page) => page.rows)
                    .map((memory) => (
                        <Card key={memory.id} className="space-y-3">
                            <SectionHeader
                                title={memory.title}
                                icon={Brain}
                                compactActions
                                actions={
                                    <DropdownMenu
                                        label={`Actions for ${memory.title}`}
                                        actions={
                                            memory.deletedAt
                                                ? [
                                                      {
                                                          id: "restore",
                                                          label: "Restore",
                                                          icon: RotateCcw,
                                                          onSelect: () =>
                                                              restore.mutate(memory),
                                                      },
                                                  ]
                                                : [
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
                                                  ]
                                        }
                                    />
                                }
                            />
                            <Markdown externalImages="ask">{memory.content}</Markdown>
                        </Card>
                    ))}
                {query.data?.pages[0]?.rows.length === 0 && (
                    <p className="text-sm text-primary-400">
                        No matching memories. Mira saves useful context automatically when
                        memory is enabled. You can also add it here.
                    </p>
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
