import { miraDefaultChatSettings, type MiraWorkspaceTab } from "@homelab/contracts/mira";
import { DropdownMenu, EmptyState, ErrorNotice, LoadingState } from "@homelab/ui";
import { useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import {
    AlertCircle,
    Bot,
    Brain,
    Cpu,
    Files,
    Globe,
    Hash,
    Network,
    RotateCcw,
    X,
} from "lucide-react";
import { type ReactNode, useLayoutEffect, useRef, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { MIRA } from "./agentAppearance";
import { ATTENTION_PRIORITY, type AttentionItem } from "./attention";
import { AttentionIcon } from "./AttentionIcon";
import { AttentionSlot } from "./AttentionSlot";
import { ChatComposer } from "./ChatComposer";
import { ChatHeader } from "./ChatHeader";
import { ChatPaneDivider } from "./ChatPaneDivider";
import { ChatWorkspacePanel } from "./ChatWorkspacePanel";
import { chatMessageSource } from "./desktopClient";
import { DraftChatSettings } from "./DraftChatSettings";
import { FileLibraryPicker } from "./FileLibraryPicker";
import { canSendMessage } from "./messageSend";
import { useAgents } from "./useAgents";
import { chatStart, useOpenChatBrowser } from "./useBrowserAccess";
import { useChannels } from "./useChannels";
import { useChatDraft } from "./useChatDraft";
import type { ChatgptConnectionState } from "./useChatgptConnection";
import { useConnectionAttention } from "./useConnectionAttention";
import { useRequestAttention } from "./useRequestAttention";

/** Start typing before a conversation exists, with an explicit path to its model, voice and attachment controls.
 * @returns A first-message composer that retains its draft and request identity after an error.
 */
export function ChatWelcome({
    channel,
    agent,
    renderHistoryControl,
    connectionControl,
    auth,
    setLibrary,
    onBrowser,
}: {
    /** The channel the new conversation is a thread of. */
    readonly channel?: string | undefined;
    /** The agent the new conversation is with, outside any channel. */
    readonly agent?: string | undefined;
    readonly renderHistoryControl: (paneOpen: boolean) => ReactNode;
    readonly connectionControl: ReactNode;
    /** The operator's ChatGPT sign-in, which signs in from the attention slot. */
    readonly auth: ChatgptConnectionState;
    readonly setLibrary: (value: "memory" | "models") => void;
    readonly onBrowser: (value: { chat: string; grant: string }) => void;
}) {
    const client = useQueryClient();
    const navigate = useNavigate();

    const [conversationId] = useState(
        () => client.getQueryData<string>(["mira-new-chat-id"]) ?? crypto.randomUUID()
    );
    useLayoutEffect(() => {
        client.setQueryData(["mira-new-chat-id"], conversationId);
    }, [client, conversationId]);
    const open = useOpenChatBrowser(
        conversationId,
        (grant) => {
            onBrowser({ chat: conversationId, grant: grant.id });
            client.removeQueries({ queryKey: ["mira-new-chat-id"], exact: true });
            void navigate({
                to: "/mira/$conversationId",
                params: { conversationId },
                search: {},
            });
        },
        true,
        { channel, agent }
    );
    const draft = useChatDraft(conversationId);
    const { text, setText } = draft;
    const [selectingFile, setSelectingFile] = useState(false);
    const [uploading, setUploading] = useState(false);
    const [tab, setTab] = useState<MiraWorkspaceTab>();
    function selectTab(next: MiraWorkspaceTab) {
        setTab(next);
        if (next === "browser" && !open.isPending) open.mutate(undefined);
    }
    const trigger = useRef<HTMLButtonElement>(null);
    const [showSettings, setShowSettings] = useState(false);
    const room = useChannels().data?.find((entry) => entry.id === channel);
    const agents = useAgents().data;
    const person = agents?.find((entry) => entry.id === agent);
    // A thread's leader answers it; otherwise the agent, or Mira.
    const answering = room ? agents?.find((entry) => entry.id === room.leader) : person;
    let title = "New chat";
    let heading = "How can Mira help?";
    if (room) {
        title = `New thread in #${room.name}`;
        heading = `#${room.name}`;
    } else if (person) {
        title = `New chat with ${person.name}`;
        heading = `How can ${person.name} help?`;
    }
    const settings = draft.settings ?? miraDefaultChatSettings;

    const start = useOperation(async (_input: undefined, signal) => {
        const source = await chatMessageSource(signal);
        await api.mira.conversations.send.mutate(
            {
                ...source,
                conversationId,
                requestId: conversationId,
                text,
                attachmentIds: draft.attachments.map((file) => file.id),
                initialSettings: chatStart(settings, { channel, agent }),
                ...(channel ? { channelId: channel } : {}),
            },
            { signal }
        );
        draft.clear();
        await navigate({
            to: "/mira/$conversationId",
            params: { conversationId },
            search: {},
        });
        if (client.getQueryData(["mira-new-chat-id"]) === conversationId)
            client.removeQueries({ queryKey: ["mira-new-chat-id"], exact: true });
    });
    const connections = useConnectionAttention(auth);
    // Before a conversation exists, the slot shows every action request that waits.
    const requests = useRequestAttention();
    const failures: AttentionItem[] = start.error
        ? [
              {
                  id: "failed:send",
                  priority: ATTENTION_PRIORITY.failed,
                  title: "Message not sent",
                  line: start.error.message,
                  picture: <AttentionIcon icon={AlertCircle} tone="danger" />,
                  body: <ErrorNotice error={start.error} />,
                  actions: [
                      {
                          label: "Dismiss",
                          icon: X,
                          variant: "secondary",
                          onClick: () => start.reset(),
                      },
                      {
                          label: "Try again",
                          icon: RotateCcw,
                          // Try again sends the draft as Send would.
                          disabled: !canSendMessage({
                              text,
                              uploading,
                              sending: start.isPending,
                              blocked: false,
                          }),
                          onClick: () => start.mutate(undefined),
                      },
                  ],
              },
          ]
        : [];
    const browserContent = open.error ? (
        <ErrorNotice error={open.error} />
    ) : (
        <LoadingState label="Opening browser…" />
    );
    return (
        <>
            <section
                id={"chat-pane-" + conversationId}
                className={`min-h-0 min-w-0 flex-col ${tab ? "chat-split:flex chat-split:flex-[0_0_var(--chat-share,40%)] hidden" : "flex flex-1"}`}
            >
                <ChatHeader
                    title={title}
                    historyControl={renderHistoryControl(Boolean(tab))}
                >
                    {connectionControl}
                    <DropdownMenu
                        label="Conversation actions"
                        triggerRef={trigger}
                        actions={[
                            {
                                id: "browser",
                                label: "Browser",
                                icon: Globe,
                                disabled: open.isPending,
                                onSelect: () => selectTab("browser"),
                            },
                            {
                                id: "assignments",
                                label: "Assignments",
                                icon: Network,
                                onSelect: () => selectTab("assignments"),
                            },
                            {
                                id: "memory",
                                label: "Memory",
                                icon: Brain,
                                onSelect: () => setLibrary("memory"),
                            },
                            {
                                id: "models",
                                label: "Models",
                                icon: Cpu,
                                onSelect: () => setLibrary("models"),
                            },
                            {
                                id: "files",
                                label: "Files",
                                icon: Files,
                                renderLink: (content) => (
                                    <Link to="/files">{content}</Link>
                                ),
                            },
                        ]}
                    />
                </ChatHeader>
                <div className="chat-welcome-scroll flex min-h-0 flex-1 flex-col overflow-y-auto">
                    <section className="chat-column my-auto shrink-0 py-5 sm:py-8 [@media(max-height:28rem)]:py-1">
                        <div className="w-full">
                            <div className="mb-6 flex flex-col items-center gap-3 text-center sm:mb-8 [@media(max-height:20rem)]:sr-only [@media(max-height:28rem)]:mb-2">
                                <div className="grid size-12 place-items-center rounded-2xl border border-accent-400/20 bg-accent-400/10 text-accent-300 [@media(max-height:28rem)]:hidden">
                                    {room ? (
                                        <Hash size={26} aria-hidden="true" />
                                    ) : (
                                        <Bot size={26} aria-hidden="true" />
                                    )}
                                </div>
                                <h2 className="text-3xl font-semibold tracking-tight text-primary-50 sm:text-4xl">
                                    {heading}
                                </h2>
                                {room?.purpose && (
                                    <p className="max-w-prose text-sm text-primary-300">
                                        {room.purpose}
                                    </p>
                                )}
                            </div>
                            <ChatComposer
                                text={text}
                                onText={setText}
                                attachments={draft.attachments}
                                onAttachments={draft.setAttachments}
                                uploading={uploading}
                                onUploading={setUploading}
                                sending={start.isPending}
                                onBrowse={() => setSelectingFile(true)}
                                onSend={() => start.mutateAsync(undefined)}
                                onSetup={() => setShowSettings(true)}
                                to={answering?.name ?? MIRA.name}
                                channel={room?.name}
                                attention={
                                    <AttentionSlot
                                        items={[
                                            ...connections,
                                            ...failures,
                                            ...requests.items,
                                        ]}
                                    />
                                }
                            />
                            {selectingFile && (
                                <FileLibraryPicker
                                    attached={draft.attachments.length}
                                    onAttach={draft.addFile}
                                    onClose={() => setSelectingFile(false)}
                                />
                            )}
                            {showSettings && (
                                <DraftChatSettings
                                    id={conversationId}
                                    settings={settings}
                                    onSave={draft.setSettings}
                                    onClose={() => setShowSettings(false)}
                                />
                            )}
                        </div>
                    </section>
                </div>
                {requests.dialog}
            </section>
            {tab && (
                <>
                    <ChatPaneDivider controls={"chat-pane-" + conversationId} />
                    <ChatWorkspacePanel
                        id={conversationId}
                        selected={tab}
                        onClose={() => {
                            setTab(undefined);
                            requestAnimationFrame(() =>
                                trigger.current?.focus({ preventScroll: true })
                            );
                        }}
                    >
                        {tab === "assignments" ? (
                            <div className="p-3 sm:p-4">
                                <EmptyState message="Nothing delegated in this conversation yet." />
                            </div>
                        ) : (
                            browserContent
                        )}
                    </ChatWorkspacePanel>
                </>
            )}
        </>
    );
}
