import { PointerActivationConstraints } from "@dnd-kit/dom";
import { DragDropProvider, DragOverlay, PointerSensor } from "@dnd-kit/react";
import type {
    MiraAgent,
    MiraChannel,
    MiraConversationSummary,
} from "@homelab/contracts/mira";
import {
    Badge,
    buttonStyles,
    ConfirmDialog,
    DropdownMenu,
    IconButton,
    SearchInput,
    Toast,
    type ToastMessage,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { Hash, PanelLeftClose, Pencil, SquarePen, Trash2 } from "lucide-react";
import { type Ref, useEffect, useRef, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { MIRA } from "./agentAppearance";
import { AgentEditor } from "./AgentEditor";
import { AgentFaces } from "./AgentFaces";
import { AgentPicture } from "./AgentPicture";
import { ChannelForm } from "./ChannelForm";
import {
    type Destination,
    groupOf,
    isAt,
    moveInput,
    placement,
    undoMove,
} from "./conversationMove";
import { ConversationRows } from "./ConversationRows";
import { type Sidebar, SidebarContext } from "./sidebarContext";
import { isSidebarOpen } from "./sidebarOpen";
import { SidebarSection } from "./SidebarSection";
import { type GroupTarget, ThreadGroup } from "./ThreadGroup";
import { useAgents } from "./useAgents";
import { useChannels } from "./useChannels";
import { useMenuPoint } from "./useMenuPoint";

/** Only a pointer drags: keyboard users move conversations from their menus. A mouse
 * drags once it moves, so a long press still opens a row or a group; a finger drags after
 * a hold, so it can still scroll the list. */
const sensors = [
    PointerSensor.configure({
        activationConstraints: (event) => [
            event.pointerType === "touch"
                ? new PointerActivationConstraints.Delay({ value: 250, tolerance: 5 })
                : new PointerActivationConstraints.Distance({ value: 5 }),
        ],
    }),
];

/** How long a request to focus a row waits for the row to show. */
const FOCUS_WAIT_MS = 3000;

/** How often the rows' times are brought up to date. */
const MINUTE_MS = 60_000;

function failure(error: unknown) {
    return error instanceof Error ? error.message : "The request failed.";
}

/**
 * Browse conversations by channel and by agent, with Mira first among the agents for her
 * own conversations, and the archive below. Right-click menus, the context-menu key and
 * Shift+F10 act on conversations and groups; dragging a conversation onto a channel, an
 * agent or Mira moves it there. A search lists the matching active and archived
 * conversations.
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
    const navigate = useNavigate();
    const [search, setSearch] = useState("");
    const searching = search.trim() !== "";
    const [channel, setChannel] = useState<MiraChannel | "new">();
    const [removingChannel, setRemovingChannel] = useState<MiraChannel>();
    const [editingAgent, setEditingAgent] = useState<MiraAgent>();
    const [removingAgent, setRemovingAgent] = useState<MiraAgent>();
    const [removingChat, setRemovingChat] = useState<{
        chat: MiraConversationSummary;
        place: string;
    }>();
    const [renaming, setRenaming] = useState<string>();
    const [focusKey, setFocusKey] = useState<string>();
    const [toast, setToast] = useState<ToastMessage>();
    const toasts = useRef(0);
    const [dragging, setDragging] = useState<string>();
    // When the rows' times were last read, so "today" moves on at midnight.
    const [now, setNow] = useState(() => new Date());
    const menu = useMenuPoint();
    const channels = useChannels();
    const agents = useAgents();
    const archivedCount = useQuery({
        queryKey: ["operations", "mira", "conversations", "count", searching && search],
        queryFn: ({ signal }) =>
            api.mira.conversations.count.query(
                { archived: true, ...(searching && { search }) },
                { signal }
            ),
    });
    const operation = useOperation(
        (call: (signal: AbortSignal) => Promise<unknown>, signal) => call(signal)
    );
    const perform = (call: (signal: AbortSignal) => Promise<unknown>) =>
        operation.mutateAsync(call);
    const file = useOperation(
        (
            input: { id: string; version: number; channel?: string; agent?: string },
            signal
        ) => api.mira.conversations.file.mutate(input, { signal })
    );
    useEffect(() => {
        const timer = setInterval(() => setNow(new Date()), MINUTE_MS);
        return () => clearInterval(timer);
    }, []);
    useEffect(() => {
        if (!focusKey) return;
        const timer = setTimeout(() => setFocusKey(undefined), FOCUS_WAIT_MS);
        return () => clearTimeout(timer);
    }, [focusKey]);

    const notify = (
        message: string,
        action?: ToastMessage["action"],
        tone?: ToastMessage["tone"]
    ) => {
        toasts.current += 1;
        setToast({
            id: toasts.current,
            message,
            ...(action && { action }),
            ...(tone && { tone }),
        });
    };
    const fail = (error: unknown) => notify(failure(error), undefined, "danger");

    // What the toast calls the place a conversation moved to.
    const nameOf = (destination: Destination) => {
        if (destination.to === "channel") {
            const channel = channels.data?.find(
                (entry) => entry.id === destination.channel
            );
            return `#${channel?.name ?? "channel"}`;
        }
        const agent = agents.data?.find((entry) => entry.id === destination.agent);
        return agent?.name ?? MIRA.name;
    };
    // Where a conversation is listed: its row while the group is open, otherwise the
    // group's heading.
    const focusIn = (chat: MiraConversationSummary, group: string) =>
        setFocusKey(
            isSidebarOpen(group, group === "mira")
                ? `chat:${group}:${chat.id}`
                : `group:${group}`
        );
    const send = (chat: MiraConversationSummary, version: number, to: Destination) =>
        file.mutateAsync({ id: chat.id, version, ...moveInput(to) });
    // Each action reports what it did with an Undo where it can be taken back, and
    // reports a failure in the same place.
    const relocate = (
        chat: MiraConversationSummary,
        destination: Destination,
        dropped: boolean
    ) => {
        const before = placement(chat);
        const sent = async () => {
            const moved = await send(chat, chat.version, destination);
            const undo = async () => {
                setToast(undefined);
                await send(chat, moved.version, undoMove(before));
                focusIn(chat, groupOf(before));
            };
            if (!dropped) focusIn(chat, groupOf(placement(moved)));
            notify(`Moved “${chat.title}” to ${nameOf(destination)}.`, {
                label: "Undo",
                onSelect: () => void undo().catch(fail),
            });
        };
        void sent().catch(fail);
    };
    const change = (
        chat: MiraConversationSummary,
        version: number,
        action: "archive" | "restore" | "delete"
    ) =>
        perform((signal) =>
            api.mira.conversations.change.mutate(
                { id: chat.id, version, action },
                { signal }
            )
        );
    const restore = async (chat: MiraConversationSummary, version: number) => {
        setToast(undefined);
        await change(chat, version, "restore");
        focusIn(chat, groupOf(placement(chat)));
    };
    const archive = async (chat: MiraConversationSummary, place: string) => {
        await change(chat, chat.version, "archive");
        setFocusKey(`group:${place}`);
        notify(`Archived “${chat.title}”.`, {
            label: "Undo",
            // Archiving raised the conversation's version by one.
            onSelect: () => void restore(chat, chat.version + 1).catch(fail),
        });
    };
    const restored = async (chat: MiraConversationSummary) => {
        await restore(chat, chat.version);
        notify(`Restored “${chat.title}”.`);
    };
    const rename = async (chat: MiraConversationSummary, title: string) => {
        await perform((signal) =>
            api.mira.conversations.rename.mutate(
                { id: chat.id, version: chat.version, title },
                { signal }
            )
        );
    };
    const sidebar: Sidebar = {
        selected,
        onSelect,
        now,
        channels: channels.data ?? [],
        agents: agents.data ?? [],
        renaming,
        setRenaming,
        focusKey,
        setFocusKey,
        rename: (chat, title) => rename(chat, title).catch(fail),
        move: (chat, destination, dropped = false) =>
            relocate(chat, destination, dropped),
        archive: (chat, place) => void archive(chat, place).catch(fail),
        restore: (chat) => void restored(chat).catch(fail),
        remove: (chat, place) => setRemovingChat({ chat, place }),
    };
    const members = (entry: MiraChannel) =>
        entry.members.flatMap(
            (id) => agents.data?.find((agent) => agent.id === id) ?? []
        );

    return (
        <SidebarContext value={sidebar}>
            <div
                className={`relative flex min-h-0 w-full flex-col gap-3 ${embedded ? "max-h-[65dvh]" : "bg-surface-heading p-3"}`}
            >
                <div className="flex min-h-10 items-center justify-between gap-1 pl-2">
                    {!embedded && (
                        <h2 className="mr-auto text-sm font-semibold text-primary-100">
                            Chat history
                        </h2>
                    )}
                    {onCollapse && (
                        <IconButton
                            icon={PanelLeftClose}
                            className="ml-auto"
                            ref={collapseRef}
                            label="Hide chat history"
                            aria-expanded
                            onClick={onCollapse}
                        />
                    )}
                </div>
                {!landing && (
                    <Link
                        to="/mira"
                        onClick={onSelect}
                        className={buttonStyles({
                            variant: "secondary",
                            fullWidth: true,
                        })}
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
                <DragDropProvider
                    sensors={sensors}
                    onDragStart={({ operation: drag }) => {
                        const data = drag.source?.data as
                            | { chat?: MiraConversationSummary }
                            | undefined;
                        setDragging(data?.chat?.title);
                    }}
                    onDragEnd={({ canceled, operation: drop }) => {
                        setDragging(undefined);
                        const target = drop.target?.data as GroupTarget | undefined;
                        const source = drop.source;
                        if (canceled || !target || source?.type !== "conversation")
                            return;
                        const { chat } = source.data as { chat: MiraConversationSummary };
                        if (!isAt(placement(chat), target.destination))
                            relocate(chat, target.destination, true);
                    }}
                >
                    <nav
                        aria-label="Conversations"
                        onContextMenu={(event) => {
                            // Rows and groups open their own menus; this is the list's.
                            if (
                                event.nativeEvent.defaultPrevented ||
                                !event.currentTarget.contains(event.target as Node) ||
                                event.target instanceof HTMLInputElement
                            )
                                return;
                            menu.open(
                                event,
                                event.target instanceof HTMLElement
                                    ? event.target
                                    : event.currentTarget
                            );
                        }}
                        className={`min-h-0 flex-1 space-y-0.5 overflow-y-auto overscroll-contain p-0.5 ${embedded ? "" : "-mr-3 pr-3.5"}`}
                    >
                        {searching ? (
                            <SidebarSection id="results" title="Results" forceOpen>
                                <ConversationRows
                                    filter={{ search }}
                                    place="results"
                                    empty="No conversations match your search."
                                />
                            </SidebarSection>
                        ) : (
                            <>
                                <SidebarSection
                                    id="channels"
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
                                            id={`channel:${entry.id}`}
                                            label={entry.name}
                                            leading={
                                                <Hash
                                                    size={14}
                                                    aria-hidden="true"
                                                    className="shrink-0 text-primary-400"
                                                />
                                            }
                                            trailing={
                                                <span className="ml-auto pl-1">
                                                    <AgentFaces agents={members(entry)} />
                                                </span>
                                            }
                                            filter={{ channel: entry.id }}
                                            target={{
                                                destination: {
                                                    to: "channel",
                                                    channel: entry.id,
                                                },
                                            }}
                                            actions={[
                                                {
                                                    id: "new",
                                                    label: "New thread",
                                                    icon: SquarePen,
                                                    renderLink: (content) => (
                                                        <Link
                                                            to="/mira"
                                                            search={{ channel: entry.id }}
                                                            onClick={onSelect}
                                                        >
                                                            {content}
                                                        </Link>
                                                    ),
                                                },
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
                                                    onSelect: () =>
                                                        setRemovingChannel(entry),
                                                },
                                            ]}
                                        />
                                    ))}
                                </SidebarSection>
                                <SidebarSection id="agents" title="Agents">
                                    <ThreadGroup
                                        id="mira"
                                        label={MIRA.name}
                                        leading={<AgentPicture agent="mira" />}
                                        trailing={
                                            <Badge className="block min-w-0 truncate">
                                                {MIRA.title}
                                            </Badge>
                                        }
                                        filter={{ mira: true }}
                                        target={{
                                            destination: { to: "agent", agent: null },
                                        }}
                                        initiallyOpen
                                        actions={[
                                            {
                                                id: "new",
                                                label: "New chat",
                                                icon: SquarePen,
                                                renderLink: (content) => (
                                                    <Link to="/mira" onClick={onSelect}>
                                                        {content}
                                                    </Link>
                                                ),
                                            },
                                        ]}
                                    />
                                    {agents.data?.map((agent) => (
                                        <ThreadGroup
                                            key={agent.id}
                                            id={`agent:${agent.id}`}
                                            label={agent.name}
                                            leading={<AgentPicture agent={agent} />}
                                            trailing={
                                                agent.title && (
                                                    <Badge className="block min-w-0 truncate">
                                                        {agent.title}
                                                    </Badge>
                                                )
                                            }
                                            filter={{ agent: agent.id }}
                                            target={{
                                                destination: {
                                                    to: "agent",
                                                    agent: agent.id,
                                                },
                                            }}
                                            actions={[
                                                {
                                                    id: "new",
                                                    label: "New conversation",
                                                    icon: SquarePen,
                                                    renderLink: (content) => (
                                                        <Link
                                                            to="/mira"
                                                            search={{
                                                                agent: agent.id,
                                                            }}
                                                            onClick={onSelect}
                                                        >
                                                            {content}
                                                        </Link>
                                                    ),
                                                },
                                                {
                                                    id: "edit",
                                                    label: "Edit agent",
                                                    icon: Pencil,
                                                    onSelect: () =>
                                                        setEditingAgent(agent),
                                                },
                                                {
                                                    id: "delete",
                                                    label: "Delete agent",
                                                    icon: Trash2,
                                                    danger: true,
                                                    onSelect: () =>
                                                        setRemovingAgent(agent),
                                                },
                                            ]}
                                        />
                                    ))}
                                </SidebarSection>
                            </>
                        )}
                        <SidebarSection
                            id="archived"
                            title="Archived"
                            count={archivedCount.data?.count}
                            initiallyOpen={false}
                            forceOpen={searching}
                        >
                            <ConversationRows
                                filter={{ archived: true, ...(searching && { search }) }}
                                place="archived"
                                empty={
                                    searching
                                        ? "No archived conversations match your search."
                                        : "No archived conversations."
                                }
                            />
                        </SidebarSection>
                    </nav>
                    <DragOverlay dropAnimation={null}>
                        {dragging && (
                            <div
                                aria-hidden="true"
                                className="w-max max-w-60 cursor-grabbing truncate rounded-lg border border-accent-400 bg-primary-800 px-2.5 py-1.5 text-sm font-medium text-primary-50 shadow-xl shadow-black/45"
                            >
                                {dragging}
                            </div>
                        )}
                    </DragOverlay>
                </DragDropProvider>
                <Toast
                    toast={toast}
                    onDismiss={() => setToast(undefined)}
                    className={`absolute z-10 ${embedded ? "inset-x-0 bottom-0" : "inset-x-3 bottom-3"}`}
                />
            </div>
            {menu.point && (
                <DropdownMenu
                    point={menu.point}
                    label="Chat history actions"
                    actions={[
                        {
                            id: "chat",
                            label: "New chat",
                            icon: SquarePen,
                            renderLink: (content) => (
                                <Link to="/mira" onClick={onSelect}>
                                    {content}
                                </Link>
                            ),
                        },
                        {
                            id: "channel",
                            label: "New channel",
                            icon: Hash,
                            onSelect: () => setChannel("new"),
                        },
                    ]}
                />
            )}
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
                        await perform((signal) =>
                            api.mira.channels.delete.mutate(
                                {
                                    id: removingChannel.id,
                                    version: removingChannel.version,
                                },
                                { signal }
                            )
                        );
                        setRemovingChannel(undefined);
                    }}
                />
            )}
            {editingAgent && (
                <AgentEditor
                    agent={editingAgent}
                    onClose={() => setEditingAgent(undefined)}
                />
            )}
            {removingAgent && (
                <ConfirmDialog
                    title="Delete agent"
                    description={`Delete ${removingAgent.name}. Conversations that run as this agent continue as Mira. Their messages remain.`}
                    confirmLabel="Delete agent"
                    onClose={() => setRemovingAgent(undefined)}
                    onConfirm={async () => {
                        await perform((signal) =>
                            api.mira.agents.delete.mutate(
                                { id: removingAgent.id, version: removingAgent.version },
                                { signal }
                            )
                        );
                        setRemovingAgent(undefined);
                    }}
                />
            )}
            {removingChat && (
                <ConfirmDialog
                    title="Delete conversation"
                    description={`Remove “${removingChat.chat.title}” and its messages. Execution audit records are retained.`}
                    confirmLabel="Delete conversation"
                    onClose={() => setRemovingChat(undefined)}
                    onConfirm={async () => {
                        const { chat, place } = removingChat;
                        await change(chat, chat.version, "delete");
                        setRemovingChat(undefined);
                        setFocusKey(`group:${place}`);
                        if (selected === chat.id) await navigate({ to: "/mira" });
                    }}
                />
            )}
        </SidebarContext>
    );
}
