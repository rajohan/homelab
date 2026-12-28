import type { MiraChannel, MiraConversationSummary } from "@homelab/contracts/mira";
import {
    ChoiceBar,
    ConfirmDialog,
    DropdownMenu,
    EmptyState,
    IconButton,
    LoadingState,
    Notice,
    SearchInput,
    Toast,
    type ToastMessage,
    useClock,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import {
    Hash,
    PanelLeftClose,
    Pencil,
    Settings,
    SquarePen,
    Trash2,
    Undo2,
} from "lucide-react";
import { Activity, type Ref, useEffect, useId, useRef, useState } from "react";

import { api } from "../../api/client";
import { NavigationDrawer } from "../../layout/NavigationDrawer";
import { useOperation } from "../operations/useOperation";
import { MIRA } from "./agentAppearance";
import { AgentFaces } from "./AgentFaces";
import { AgentPicture } from "./AgentPicture";
import { ChannelForm } from "./ChannelForm";
import { ChatPaneDivider } from "./ChatPaneDivider";
import {
    type Destination,
    groupOf,
    isAt,
    moveInput,
    placement,
    undoMove,
} from "./conversationMove";
import { ConversationRows } from "./ConversationRows";
import { MoveSurface } from "./MoveSurface";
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

/** How long a request to focus a row waits for the row to show. */
const FOCUS_WAIT_MS = 3000;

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
    drawer,
    onCollapse,
    collapseRef,
}: {
    readonly onCollapse: () => void;
    readonly collapseRef?: Ref<HTMLButtonElement>;
    readonly drawer: boolean;
    readonly selected?: string | undefined;
}) {
    const historyId = useId();
    const onSelect = drawer ? onCollapse : undefined;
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
    const manageAgents = () => void navigate({ to: "/settings", hash: "agents" });
    const [removingChat, setRemovingChat] = useState<{
        chat: MiraConversationSummary;
        place: string;
    }>();
    const [renaming, setRenaming] = useState<string>();
    const [focusKey, setFocusKey] = useState<string>();
    const [toast, setToast] = useState<ToastMessage>();
    const toasts = useRef(0);
    const now = useClock("minute");
    const menu = useMenuPoint();
    const channels = useChannels();
    const agents = useAgents();
    const unread = useUnreadTotals();
    const totals = unread.data;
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
        enabled: !unreadOnly,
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
        (input: Parameters<typeof api.mira.conversations.file.mutate>[0], signal) =>
            api.mira.conversations.file.mutate(input, { signal })
    );
    useEffect(() => {
        if (!focusKey) return;
        const timer = setTimeout(() => setFocusKey(undefined), FOCUS_WAIT_MS);
        return () => clearTimeout(timer);
    }, [focusKey]);

    const notify = (
        message: string,
        action?: ToastMessage["action"],
        tone: ToastMessage["tone"] = "positive"
    ) => {
        toasts.current += 1;
        setToast({
            id: toasts.current,
            message,
            ...(action && { action }),
            tone,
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
    const focusIn = (chat: MiraConversationSummary, group: string) => {
        const archived = group === "archived";
        if (searching) {
            setFocusKey(`chat:${archived ? "archived" : "results"}:${chat.id}`);
            return;
        }
        const parent = group.startsWith("channel:") ? "channels" : "agents";
        const section = archived ? "archived" : parent;
        if (!isSidebarOpen(`section:${section}`, !archived)) {
            setFocusKey(`group:${section}`);
            return;
        }
        const visible =
            archived ||
            (unreadOnly
                ? isSidebarOpen(`unread:${group}`, true)
                : isSidebarOpen(group, group === "mira"));
        setFocusKey(visible ? `chat:${group}:${chat.id}` : `group:${group}`);
    };
    // Restore and move together. Dropping back on the original channel must
    // keep the thread's own responder even if the channel leader changed.
    const relocate = async (
        chat: MiraConversationSummary,
        destination: Destination,
        dropped: boolean
    ) => {
        const before = placement(chat);
        const previous = undoMove(before);
        const archived = chat.archivedAt !== null;
        const moved = await file.mutateAsync({
            id: chat.id,
            version: chat.version,
            ...moveInput(isAt(before, destination) ? previous : destination),
            ...(archived && { archived: false }),
        });
        const undo = async () => {
            setToast(undefined);
            await file.mutateAsync({
                id: chat.id,
                version: moved.version,
                ...moveInput(previous),
                ...(archived && { archived: true }),
            });
            focusIn(chat, archived ? "archived" : groupOf(before));
        };
        if (!dropped) focusIn(chat, groupOf(placement(moved)));
        const action = archived ? "Restored" : "Moved";
        notify(`${action} “${chat.title}” to ${nameOf(destination)}.`, {
            label: "Undo",
            icon: Undo2,
            onSelect: () => void undo().catch(fail),
        });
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
            icon: Undo2,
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
            void relocate(chat, destination, dropped).catch(fail),
        archive: (chat, place) => void archive(chat, place).catch(fail),
        restore: (chat) => void restored(chat).catch(fail),
        remove: (chat, place) => setRemovingChat({ chat, place }),
        mark: (chat, read) => void mark(chat, read).catch(fail),
    };
    const members = (entry: MiraChannel) =>
        entry.members.flatMap(
            (id) => agents.data?.find((agent) => agent.id === id) ?? []
        );

    const history = (
        <>
            <div className="relative flex size-full min-h-0 flex-col gap-3 overflow-clip bg-surface-heading p-3">
                <div className="flex min-h-10 items-center justify-between gap-1 pl-2">
                    <h2 className="mr-auto text-sm font-semibold text-primary-100">
                        Chat history
                    </h2>
                    <IconButton
                        icon={PanelLeftClose}
                        className="ml-auto"
                        ref={collapseRef}
                        label="Hide chat history"
                        aria-expanded
                        onClick={onCollapse}
                    />
                </div>
                <SearchInput
                    label="Search conversations"
                    maxLength={160}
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
                <MoveSurface
                    onFinish={(item, target) => {
                        if (!target || typeof target === "string" || !("chat" in item))
                            return;
                        const { chat } = item;
                        const archived = chat.archivedAt !== null;
                        if ("archive" in target) {
                            if (!archived) void archive(chat).catch(fail);
                        } else if (
                            archived ||
                            !isAt(placement(chat), target.destination)
                        ) {
                            sidebar.move(chat, target.destination, true);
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
                        className="-mr-3 min-h-0 flex-1 space-y-0.5 overflow-y-auto overscroll-contain p-0.5 pr-3.5"
                    >
                        {unreadOnly && !searching && unread.isPending && (
                            <LoadingState label="Loading unread conversations…" />
                        )}
                        {unreadOnly && !searching && unread.isError && (
                            <Notice tone="warning">
                                Could not refresh unread conversations. Retrying…
                            </Notice>
                        )}
                        {unreadOnly &&
                            !searching &&
                            unread.isSuccess &&
                            totals?.total === 0 &&
                            !kept && <EmptyState message="No unread conversations." />}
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
                                        label: "Manage agents",
                                        icon: Settings,
                                        onSelect: manageAgents,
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
                                            leading={
                                                <AgentPicture size="md" agent="mira" />
                                            }
                                            subtitle={MIRA.title}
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
                                            leading={
                                                <AgentPicture size="md" agent={agent} />
                                            }
                                            subtitle={agent.title}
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
                </MoveSurface>
                <Toast
                    toast={toast}
                    onDismiss={() => setToast(undefined)}
                    className="absolute inset-x-3 bottom-3 z-10"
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
                            label: "Manage agents",
                            icon: Settings,
                            onSelect: manageAgents,
                        },
                    ]}
                />
            )}
        </>
    );
    return (
        <SidebarContext value={sidebar}>
            {drawer ? (
                // The channel editor lives in the dashboard, outside the temporary drawer.
                <Activity mode={channel ? "hidden" : "visible"}>
                    <NavigationDrawer label="Chat history" onClose={onCollapse}>
                        {history}
                    </NavigationDrawer>
                </Activity>
            ) : (
                <>
                    <aside
                        id={historyId}
                        className="chat-split:flex hidden w-(--history-share,clamp(16rem,24%,20rem)) shrink-0 group-has-[[data-chat-side-pane]]/workspace:hidden"
                    >
                        {history}
                    </aside>
                    <ChatPaneDivider controls={historyId} pane="history" />
                </>
            )}
            {channel && (
                <ChannelForm
                    key={channel === "new" ? "new" : channel.id + ":" + channel.version}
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
