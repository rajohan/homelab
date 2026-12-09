import type {
    MiraChannel,
    MiraConversationCursor,
    MiraFolder,
} from "@homelab/contracts/mira";
import {
    buttonStyles,
    ChoiceBar,
    ConfirmDialog,
    FieldsForm,
    IconButton,
    InfiniteScrollTrigger,
    LoadingState,
    Modal,
    queryRefresh,
    SearchInput,
} from "@homelab/ui";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import {
    Folder,
    Hash,
    PanelLeftClose,
    Pencil,
    SquarePen,
    Trash2,
    UserRound,
} from "lucide-react";
import { Fragment, type Ref, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { ChannelForm } from "./ChannelForm";
import { ConversationLink } from "./ConversationLink";
import { SidebarSection } from "./SidebarSection";
import { ThreadGroup } from "./ThreadGroup";
import { useAgents } from "./useAgents";
import { useChannels, useFolders } from "./useChannels";

/**
 * Browse searchable conversations with explicit archive filtering and bounded pages,
 * grouped by channel, agent and folder above the full history.
 * @returns The same history list for the desktop rail and mobile history dialog.
 */
export function ConversationList({
    selected,
    onSelect,
    onCollapse,
    collapseRef,
    embedded = false,
    landing = false,
}: {
    readonly onCollapse?: () => void;
    readonly collapseRef?: Ref<HTMLButtonElement>;
    readonly embedded?: boolean;
    readonly landing?: boolean;
    readonly onSelect?: () => void;
    readonly selected?: string | undefined;
}) {
    const [search, setSearch] = useState("");
    const [archived, setArchived] = useState(false);
    const [expanded, setExpanded] = useState<string | null>(null);
    const [channel, setChannel] = useState<MiraChannel | "new">();
    const [removingChannel, setRemovingChannel] = useState<MiraChannel>();
    const [folder, setFolder] = useState<MiraFolder | "new">();
    const [removingFolder, setRemovingFolder] = useState<MiraFolder>();
    const channels = useChannels();
    const folders = useFolders();
    const agents = useAgents();
    const saveFolder = useOperation((name: string) =>
        api.mira.folders.save.mutate({
            ...(folder && folder !== "new"
                ? { id: folder.id, version: folder.version }
                : {}),
            name,
        })
    );
    const deleteChannel = useOperation((target: MiraChannel) =>
        api.mira.channels.delete.mutate({ id: target.id, version: target.version })
    );
    const deleteFolder = useOperation((target: MiraFolder) =>
        api.mira.folders.delete.mutate({ id: target.id, version: target.version })
    );
    const filter = JSON.stringify([search, archived]);
    const latest = useQuery({
        queryKey: ["operations", "mira", "conversations", search, archived, "latest"],
        queryFn: ({ signal }) =>
            api.mira.conversations.list.query({ search, archived }, { signal }),
        ...queryRefresh("fast"),
    });
    const history = useInfiniteQuery({
        queryKey: [
            "operations",
            "mira",
            "conversations",
            search,
            archived,
            "history",
            latest.data?.nextCursor,
        ],
        initialPageParam: latest.data?.nextCursor as MiraConversationCursor | undefined,
        enabled: expanded === filter && !!latest.data?.nextCursor,
        queryFn: ({ pageParam, signal }) =>
            api.mira.conversations.list.query(
                { search, archived, ...(pageParam ? { before: pageParam } : {}) },
                { signal }
            ),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        staleTime: Infinity,
        refetchOnWindowFocus: false,
        refetchOnReconnect: false,
    });
    const rows = [
        ...(latest.data?.rows ?? []),
        ...(history.data?.pages.flatMap((page) => page.rows) ?? []),
    ];
    const byId = new Map<string, (typeof rows)[number]>();
    for (const chat of rows) if (!byId.has(chat.id)) byId.set(chat.id, chat);
    const conversations = [...byId.values()];
    const hasMore = history.data ? history.hasNextPage : !!latest.data?.nextCursor;
    // Channels, agents and folders group the active conversations; a search or the
    // archive shows the plain list.
    const grouped = !search.trim() && !archived;
    let empty = archived ? "No archived conversations." : "No conversations yet.";
    if (search.trim()) empty = "No conversations match your search.";
    const today = new Date(latest.dataUpdatedAt);
    const yesterday = new Date(today);
    yesterday.setDate(today.getDate() - 1);
    const group = (value: string) => {
        const date = new Date(value);
        if (date.toDateString() === today.toDateString()) return "Today";
        if (date.toDateString() === yesterday.toDateString()) return "Yesterday";
        return date.toLocaleDateString("en-GB", { month: "long", year: "numeric" });
    };
    return (
        <div
            className={`flex min-h-0 w-full flex-col gap-3 ${embedded ? "max-h-[65dvh]" : "bg-surface-heading p-3"}`}
        >
            {!embedded && (
                <div className="flex min-h-10 items-center justify-between gap-2 pl-2">
                    <h2 className="text-sm font-semibold text-primary-100">
                        Chat history
                    </h2>
                    {onCollapse && (
                        <IconButton
                            icon={PanelLeftClose}
                            ref={collapseRef}
                            label="Hide chat history"
                            aria-expanded
                            onClick={onCollapse}
                        />
                    )}
                </div>
            )}
            {!landing && (
                <Link
                    to="/mira"
                    onClick={onSelect}
                    className={buttonStyles({ variant: "secondary", fullWidth: true })}
                >
                    <SquarePen size={16} aria-hidden="true" />
                    New chat
                </Link>
            )}
            <SearchInput
                label="Search conversations"
                value={search}
                onChange={setSearch}
                placeholder="Search history…"
            />
            <ChoiceBar
                fullWidth
                label="Conversation history"
                value={archived ? "archived" : "active"}
                options={[
                    { value: "active", label: "Active" },
                    { value: "archived", label: "Archived" },
                ]}
                onChange={(value) => setArchived(value === "archived")}
            />
            <nav
                aria-label="Conversations"
                className="min-h-0 flex-1 space-y-0.5 overflow-y-auto overscroll-contain p-0.5"
            >
                {grouped && (
                    <>
                        <SidebarSection
                            title="Channels"
                            addLabel="New channel"
                            onAdd={() => setChannel("new")}
                        >
                            {channels.data?.length === 0 && (
                                <p className="px-2.5 pb-1 text-xs text-primary-400">
                                    Group agents in a channel to work together.
                                </p>
                            )}
                            {channels.data?.map((entry) => (
                                <ThreadGroup
                                    key={entry.id}
                                    label={entry.name}
                                    icon={Hash}
                                    filter={{ channel: entry.id }}
                                    start={{ channel: entry.id }}
                                    selected={selected}
                                    onSelect={onSelect}
                                    actions={[
                                        {
                                            id: "edit",
                                            label: "Edit channel",
                                            icon: Pencil,
                                            onSelect: () => setChannel(entry),
                                        },
                                        {
                                            id: "delete",
                                            label: "Delete channel",
                                            icon: Trash2,
                                            danger: true,
                                            onSelect: () => setRemovingChannel(entry),
                                        },
                                    ]}
                                />
                            ))}
                        </SidebarSection>
                        {!!agents.data?.length && (
                            <SidebarSection title="Agents">
                                {agents.data.map((agent) => (
                                    <ThreadGroup
                                        key={agent.id}
                                        label={agent.name}
                                        icon={UserRound}
                                        filter={{ agent: agent.id }}
                                        start={{ agent: agent.id }}
                                        selected={selected}
                                        onSelect={onSelect}
                                    />
                                ))}
                            </SidebarSection>
                        )}
                        <SidebarSection
                            title="Folders"
                            addLabel="New folder"
                            onAdd={() => setFolder("new")}
                        >
                            {folders.data?.length === 0 && (
                                <p className="px-2.5 pb-1 text-xs text-primary-400">
                                    File a conversation from its menu.
                                </p>
                            )}
                            {folders.data?.map((entry) => (
                                <ThreadGroup
                                    key={entry.id}
                                    label={entry.name}
                                    icon={Folder}
                                    filter={{ folder: entry.id }}
                                    selected={selected}
                                    onSelect={onSelect}
                                    actions={[
                                        {
                                            id: "rename",
                                            label: "Rename folder",
                                            icon: Pencil,
                                            onSelect: () => setFolder(entry),
                                        },
                                        {
                                            id: "delete",
                                            label: "Delete folder",
                                            icon: Trash2,
                                            danger: true,
                                            onSelect: () => setRemovingFolder(entry),
                                        },
                                    ]}
                                />
                            ))}
                        </SidebarSection>
                        <h3 className="px-2.5 pt-2 text-xs font-medium text-primary-400">
                            All chats
                        </h3>
                    </>
                )}
                {latest.isPending && <LoadingState label="Loading conversations…" />}
                {latest.data && conversations.length === 0 && (
                    <p className="px-2.5 text-sm text-primary-400">{empty}</p>
                )}
                {conversations.map((chat, index) => (
                    <Fragment key={chat.id}>
                        {(!index ||
                            group(chat.updatedAt) !==
                                group(conversations[index - 1]!.updatedAt)) && (
                            <h4 className="px-2.5 pt-4 pb-1 text-xs font-medium text-primary-400">
                                {group(chat.updatedAt)}
                            </h4>
                        )}
                        <ConversationLink
                            chat={chat}
                            selected={selected}
                            onSelect={onSelect}
                        />
                    </Fragment>
                ))}
                <InfiniteScrollTrigger
                    itemCount={conversations.length}
                    hasMore={hasMore}
                    loading={history.isFetching}
                    refreshing={latest.isFetching}
                    error={latest.error ?? history.error ?? undefined}
                    onLoadMore={() => {
                        if (latest.isError) void latest.refetch();
                        else if (history.isError) void history.refetch();
                        else {
                            setExpanded(filter);
                            if (history.data) void history.fetchNextPage();
                        }
                    }}
                />
            </nav>
            {channel && (
                <ChannelForm
                    channel={channel === "new" ? undefined : channel}
                    onClose={() => setChannel(undefined)}
                />
            )}
            {removingChannel && (
                <ConfirmDialog
                    title="Delete channel"
                    description={`Delete #${removingChannel.name}. Its threads remain as ordinary conversations, with their messages.`}
                    confirmLabel="Delete channel"
                    onClose={() => setRemovingChannel(undefined)}
                    onConfirm={async () => {
                        await deleteChannel.mutateAsync(removingChannel);
                        setRemovingChannel(undefined);
                    }}
                />
            )}
            {folder && (
                <Modal
                    title={folder === "new" ? "New folder" : "Rename folder"}
                    onClose={() => setFolder(undefined)}
                >
                    <FieldsForm
                        fields={[
                            {
                                name: "name",
                                label: "Name",
                                initial: folder === "new" ? "" : folder.name,
                                maximum: 60,
                            },
                        ]}
                        submitLabel="Save folder"
                        onCancel={() => setFolder(undefined)}
                        onSubmit={async (values) => {
                            await saveFolder.mutateAsync(values.name ?? "");
                            setFolder(undefined);
                        }}
                    />
                </Modal>
            )}
            {removingFolder && (
                <ConfirmDialog
                    title="Delete folder"
                    description={`Delete the folder ${removingFolder.name}. Its conversations remain, outside any folder.`}
                    confirmLabel="Delete folder"
                    onClose={() => setRemovingFolder(undefined)}
                    onConfirm={async () => {
                        await deleteFolder.mutateAsync(removingFolder);
                        setRemovingFolder(undefined);
                    }}
                />
            )}
        </div>
    );
}
