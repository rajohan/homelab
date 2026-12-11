import { Accessibility, PointerActivationConstraints } from "@dnd-kit/dom";
import { DragDropProvider, DragOverlay, PointerSensor } from "@dnd-kit/react";
import type {
    MiraAgent,
    MiraChannel,
    MiraConversationSummary,
} from "@homelab/contracts/mira";
import {
    Badge,
    ChoiceBar,
    ConfirmDialog,
    DropdownMenu,
    IconButton,
    SearchInput,
    Toast,
    type ToastMessage,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import {
    Hash,
    PanelLeftClose,
    Pencil,
    SquarePen,
    Trash2,
    UserRoundPlus,
} from "lucide-react";
import { type ComponentProps, type Ref, useEffect, useRef, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { MIRA } from "./agentAppearance";
import { AgentEditor } from "./AgentEditor";
import { AgentFaces } from "./AgentFaces";
import { AgentPicture } from "./AgentPicture";
import { ChannelForm } from "./ChannelForm";
import {
    type Destination,
    type DropTarget,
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
import { ThreadGroup } from "./ThreadGroup";
import { unreadCount } from "./unreadCount";
import { useAgents } from "./useAgents";
import { useChannels } from "./useChannels";
import { useMenuPoint } from "./useMenuPoint";
import { useUnreadSticky } from "./useUnreadSticky";
import { useUnreadTotals } from "./useUnreadTotals";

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

/** The toast reports what a drop did, so the drag library announces nothing of its own:
 * its announcements read out internal ids. Its instructions, read with each row, give
 * the keyboard's way instead of a keyboard drag the list does not offer.
 * @param defaults - The drag library's own plugins.
 * @returns Them with its accessibility plugin configured so. */
const plugins: NonNullable<ComponentProps<typeof DragDropProvider>["plugins"]> = (
    defaults
) => [
    ...defaults.filter((plugin) => plugin !== Accessibility),
    Accessibility.configure({
        announcements: {},
        screenReaderInstructions: {
            draggable:
                "Drag onto a channel, an agent, Mira or Archived to move it there. From the keyboard, Move to, Archive and Restore are in its menu.",
        },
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
 * own conversations, and the archive below. Each channel, agent and Mira starts a
 * conversation from its add button. Right-click menus, the context-menu key and
 * Shift+F10 act on sections, groups and conversations; dragging a conversation onto a
 * channel, an agent or Mira moves it there. A search lists the matching active and
 * archived conversations. All or Unread chooses between every conversation and the
 * active ones with unread messages, in the channels and agents that have any; Unread
 * keeps the conversation the operator opens from it, shown as read, until they open
 * another, choose All or reload.
 * @returns The same history list for the desktop rail and mobile history dialog.
 */
export function ConversationList({
    selected,
    onSelect,
    onCollapse,
    collapseRef,
    embedded = false,
}: {
    readonly onCollapse?: () => void;
    readonly collapseRef?: Ref<HTMLButtonElement>;
    readonly embedded?: boolean;
    readonly onSelect?: () => void;
    readonly selected?: string | undefined;
}) {
    const navigate = useNavigate();
    const [search, setSearch] = useState("");
    const searching = search.trim() !== "";
    const [show, setShow] = useState<"all" | "unread">("all");
    const unreadOnly = show === "unread";
    const only = unreadOnly ? ({ unread: true } as const) : {};
    const { sticky, opened } = useUnreadSticky({ active: unreadOnly, selected });
    // Where the kept conversation is listed, which stays shown though nothing there is unread.
    const kept = sticky && !searching ? sticky.row : undefined;
    const [channel, setChannel] = useState<MiraChannel | "new">();
    const [removingChannel, setRemovingChannel] = useState<MiraChannel>();
    const [editingAgent, setEditingAgent] = useState<MiraAgent | "new">();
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
    const totals = useUnreadTotals().data;
    const channelUnread = new Map(
        totals?.channels.map((entry) => [entry.id, entry.unread])
    );
    const agentUnread = new Map(totals?.agents.map((entry) => [entry.id, entry.unread]));
    const shownChannels = (channels.data ?? []).filter(
        (entry) =>
            !unreadOnly || channelUnread.has(entry.id) || kept?.channelId === entry.id
    );
    const shownAgents = (agents.data ?? []).filter(
        (agent) =>
            !unreadOnly ||
            agentUnread.has(agent.id) ||
            (kept !== undefined && !kept.channelId && kept.agentId === agent.id)
    );
    const miraUnread = totals?.mira ?? 0;
    const agentsUnread = (totals?.agents ?? []).reduce(
        (sum, entry) => sum + entry.unread,
        miraUnread
    );
    const channelsUnread = (totals?.channels ?? []).reduce(
        (sum, entry) => sum + entry.unread,
        0
    );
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
            input: {
                id: string;
                version: number;
                channel?: string;
                agent?: string | null;
            },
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
    // A dropped conversation leaves focus where it is; one archived from its menu leaves
    // it on its group, `place`.
    const archive = async (chat: MiraConversationSummary, place?: string) => {
        await change(chat, chat.version, "archive");
        if (place) setFocusKey(`group:${place}`);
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
    // An archived conversation dropped on a channel, an agent or Mira is restored there;
    // Undo takes it back and archives it again.
    const reopen = async (chat: MiraConversationSummary, destination: Destination) => {
        setToast(undefined);
        const before = placement(chat);
        await change(chat, chat.version, "restore");
        // Restoring raised the conversation's version by one.
        let version = chat.version + 1;
        const moving = !isAt(before, destination);
        if (moving) {
            const moved = await send(chat, version, destination);
            version = moved.version;
        }
        const undo = async () => {
            setToast(undefined);
            if (moving) {
                const back = await send(chat, version, undoMove(before));
                version = back.version;
            }
            await change(chat, version, "archive");
        };
        notify(`Restored “${chat.title}” to ${nameOf(destination)}.`, {
            label: "Undo",
            onSelect: () => void undo().catch(fail),
        });
    };
    const rename = async (chat: MiraConversationSummary, title: string) => {
        await perform((signal) =>
            api.mira.conversations.rename.mutate(
                { id: chat.id, version: chat.version, title },
                { signal }
            )
        );
    };
    const mark = (chat: MiraConversationSummary, read: boolean) =>
        perform((signal) =>
            read
                ? api.mira.conversations.markRead.mutate({ id: chat.id }, { signal })
                : api.mira.conversations.markUnread.mutate({ id: chat.id }, { signal })
        );
    const sidebar: Sidebar = {
        selected,
        onSelect,
        open: (chat, place) => {
            opened(chat, place === "results" ? search : undefined);
            onSelect?.();
        },
        sticky,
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
        mark: (chat, read) => void mark(chat, read).catch(fail),
    };
    const members = (entry: MiraChannel) =>
        entry.members.flatMap(
            (id) => agents.data?.find((agent) => agent.id === id) ?? []
        );

    return (
        <SidebarContext value={sidebar}>
            <div
                className={`relative flex min-h-0 w-full flex-col gap-3 ${embedded ? "" : "bg-surface-heading p-3"}`}
            >
                {/* The dialog that embeds the list has its own title. */}
                {!embedded && (
                    <div className="flex min-h-10 items-center justify-between gap-1 pl-2">
                        <h2 className="mr-auto text-sm font-semibold text-primary-100">
                            Chat history
                        </h2>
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
                )}
                <SearchInput
                    label="Search conversations"
                    value={search}
                    onChange={setSearch}
                    placeholder="Search history…"
                />
                <ChoiceBar
                    label="Show conversations"
                    value={show}
                    onChange={setShow}
                    fullWidth
                    options={[
                        { value: "all", label: "All" },
                        {
                            value: "unread",
                            label: "Unread",
                            ...(totals && totals.total > 0
                                ? { badge: unreadCount(totals.total) }
                                : {}),
                        },
                    ]}
                />
                <DragDropProvider
                    sensors={sensors}
                    plugins={plugins}
                    onDragStart={({ operation: drag }) => {
                        const data = drag.source?.data as
                            | { chat?: MiraConversationSummary }
                            | undefined;
                        setDragging(data?.chat?.title);
                    }}
                    onDragEnd={({ canceled, operation: drop }) => {
                        setDragging(undefined);
                        const target = drop.target?.data as DropTarget | undefined;
                        const source = drop.source;
                        if (canceled || !target || source?.type !== "conversation")
                            return;
                        const { chat } = source.data as { chat: MiraConversationSummary };
                        const archived = chat.archivedAt !== null;
                        if ("archive" in target) {
                            if (!archived) void archive(chat).catch(fail);
                        } else if (archived) {
                            void reopen(chat, target.destination).catch(fail);
                        } else if (!isAt(placement(chat), target.destination)) {
                            relocate(chat, target.destination, true);
                        }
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
                        // The dialog that embeds the list scrolls it; the rail scrolls its own.
                        className={`space-y-0.5 p-0.5 ${embedded ? "" : "-mr-3 min-h-0 flex-1 overflow-y-auto overscroll-contain pr-3.5"}`}
                    >
                        {unreadOnly && !searching && totals?.total === 0 && !kept && (
                            <p className="grid min-h-16 place-items-center rounded-lg border border-dashed border-primary-600 px-3 text-center text-sm text-primary-400">
                                No unread conversations.
                            </p>
                        )}
                        {searching && (
                            <SidebarSection id="results" title="Results" forceOpen>
                                <ConversationRows
                                    filter={{ search, ...only }}
                                    place="results"
                                    empty="No conversations match your search."
                                />
                            </SidebarSection>
                        )}
                        {!searching &&
                            (!unreadOnly ||
                                channelsUnread > 0 ||
                                Boolean(kept?.channelId)) && (
                                <SidebarSection
                                    id="channels"
                                    title="Channels"
                                    unread={channelsUnread}
                                    add={{
                                        label: "New channel",
                                        onSelect: () => setChannel("new"),
                                    }}
                                >
                                    {channels.data?.length === 0 && (
                                        <p className="px-2.5 pb-1 text-xs text-primary-400">
                                            Group agents in a channel to work together.
                                        </p>
                                    )}
                                    {shownChannels.map((entry) => (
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
                                            filter={{ channel: entry.id, ...only }}
                                            unread={channelUnread.get(entry.id) ?? 0}
                                            target={{
                                                destination: {
                                                    to: "channel",
                                                    channel: entry.id,
                                                },
                                            }}
                                            start={{
                                                label: "New thread",
                                                title: `New thread in #${entry.name}`,
                                                search: { channel: entry.id },
                                            }}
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
                                                    onSelect: () =>
                                                        setRemovingChannel(entry),
                                                },
                                            ]}
                                        />
                                    ))}
                                </SidebarSection>
                            )}
                        {!searching &&
                            (!unreadOnly ||
                                agentsUnread > 0 ||
                                (kept !== undefined && !kept.channelId)) && (
                                <SidebarSection
                                    id="agents"
                                    title="Agents"
                                    unread={agentsUnread}
                                    add={{
                                        label: "New agent",
                                        onSelect: () => setEditingAgent("new"),
                                    }}
                                >
                                    {(!unreadOnly ||
                                        miraUnread > 0 ||
                                        (kept !== undefined &&
                                            !kept.channelId &&
                                            !kept.agentId)) && (
                                        <ThreadGroup
                                            id="mira"
                                            label={MIRA.name}
                                            leading={<AgentPicture agent="mira" />}
                                            trailing={
                                                <Badge className="block min-w-0 truncate">
                                                    {MIRA.title}
                                                </Badge>
                                            }
                                            filter={{ mira: true, ...only }}
                                            unread={miraUnread}
                                            target={{
                                                destination: { to: "agent", agent: null },
                                            }}
                                            initiallyOpen
                                            start={{
                                                label: "New chat",
                                                title: `New chat with ${MIRA.name}`,
                                            }}
                                        />
                                    )}
                                    {shownAgents.map((agent) => (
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
                                            filter={{ agent: agent.id, ...only }}
                                            unread={agentUnread.get(agent.id) ?? 0}
                                            target={{
                                                destination: {
                                                    to: "agent",
                                                    agent: agent.id,
                                                },
                                            }}
                                            start={{
                                                label: "New chat",
                                                title: `New chat with ${agent.name}`,
                                                search: { agent: agent.id },
                                            }}
                                            actions={[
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
                            )}
                        {/* Archived conversations are not counted as unread. */}
                        {!unreadOnly && (
                            <SidebarSection
                                id="archived"
                                title="Archived"
                                count={archivedCount.data?.count}
                                drop={{ archive: true }}
                                initiallyOpen={false}
                                forceOpen={searching}
                            >
                                <ConversationRows
                                    filter={{
                                        archived: true,
                                        ...(searching && { search }),
                                    }}
                                    place="archived"
                                    empty={
                                        searching
                                            ? "No archived conversations match your search."
                                            : "No archived conversations."
                                    }
                                />
                            </SidebarSection>
                        )}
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
                    className={`z-10 ${embedded ? "sticky bottom-0 -mt-3" : "absolute inset-x-3 bottom-3"}`}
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
                                <Link
                                    to="/mira"
                                    search={{ new: true }}
                                    onClick={onSelect}
                                >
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
                        {
                            id: "agent",
                            label: "New agent",
                            icon: UserRoundPlus,
                            onSelect: () => setEditingAgent("new"),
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
                    agent={editingAgent === "new" ? undefined : editingAgent}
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
