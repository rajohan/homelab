import {
    type MiraChatSettings,
    miraDefaultChatSettings,
    type MiraWorkspaceTab,
} from "@homelab/contracts/mira";
import {
    Button,
    DropdownMenu,
    EmptyState,
    ErrorNotice,
    LoadingState,
    type PopoverControl,
} from "@homelab/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import {
    AlertCircle,
    Bot,
    Brain,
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
import { chatMessage } from "./chatCommands";
import { ChatComposer } from "./ChatComposer";
import { ChatHeader } from "./ChatHeader";
import { ChatModelControl } from "./ChatModelControl";
import { ChatPaneDivider } from "./ChatPaneDivider";
import { ChatSettings } from "./ChatSettings";
import { ChatSpeakers } from "./ChatSpeakers";
import { ChatWorkspacePanel } from "./ChatWorkspacePanel";
import { chatMessageSource } from "./desktopClient";
import { DraftChatSettings } from "./DraftChatSettings";
import { FileLibraryPicker } from "./FileLibraryPicker";
import { canSendMessage } from "./messageSend";
import { shownChoice } from "./modelChoices";
import { ProviderQuota } from "./ProviderQuota";
import { useAgents } from "./useAgents";
import { useOpenChatBrowser } from "./useBrowserAccess";
import { useChannels } from "./useChannels";
import { useChatDraft } from "./useChatDraft";
import type { ChatgptConnectionState } from "./useChatgptConnection";
import { useChatModels } from "./useChatModels";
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
    onMemory,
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
    /** Open the Memory library. */
    readonly onMemory: () => void;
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
    const draft = useChatDraft(conversationId);
    const modelControl = useRef<PopoverControl>(null);
    const channels = useChannels();
    const room = channels.data?.find((entry) => entry.id === channel);
    const profiles = useAgents();
    const agents = profiles.data;
    // The route owns the recipient. Switching between Mira, a specialist and a
    // channel keeps the shared draft without carrying its last recipient along.
    const lead = channel ? room?.leader : agent;
    const speaker = agents?.find((entry) => entry.id === lead);
    const { agent: _, ...settings }: MiraChatSettings =
        draft.settings ?? miraDefaultChatSettings;
    const begin = lead ? { ...settings, agent: lead } : settings;
    const initial = {
        initialSettings: begin,
        ...(channel ? { channelId: channel } : {}),
    };
    function saveDraft({ agent: next, ...rest }: MiraChatSettings) {
        draft.setSettings(rest);
        if (!channel && next !== agent)
            void navigate({
                to: "/mira",
                search: { new: true, ...(next ? { agent: next } : {}) },
                replace: true,
            });
    }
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
        initial
    );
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
    let title = "New chat";
    let heading = "How can Mira help?";
    if (room) {
        title = `New thread in #${room.name}`;
        heading = `#${room.name}`;
    } else if (speaker) {
        title = `New chat with ${speaker.name}`;
        heading = `How can ${speaker.name} help?`;
    }
    const catalog = useChatModels();
    const fresh = !catalog.isError && !!catalog.data?.fresh;
    const shown = shownChoice(begin, speaker, catalog.data);
    const model = catalog.data?.models.find((entry) => entry.model === shown.model);

    const start = useOperation(async (_input: undefined, signal) => {
        const source = await chatMessageSource(signal);
        await api.mira.conversations.send.mutate(
            {
                ...source,
                conversationId,
                requestId: conversationId,
                ...chatMessage(text),
                attachmentIds: draft.attachments.map((file) => file.id),
                ...initial,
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
    if ((channel && !room) || (lead && !speaker)) {
        const missing = channel && !room ? channels : profiles;
        if (missing.isPending) return <LoadingState label="Loading chat…" />;
        return (
            <div className="mx-auto grid max-w-lg min-w-0 auto-rows-min gap-3 overflow-y-auto p-4">
                <ErrorNotice
                    error={
                        missing.error ??
                        new Error(
                            channel && !room
                                ? "Channel unavailable."
                                : "Agent unavailable."
                        )
                    }
                />
                <Button
                    icon={RotateCcw}
                    busy={missing.isFetching}
                    onClick={() => void missing.refetch()}
                >
                    Try again
                </Button>
                <Button
                    icon={Bot}
                    variant="secondary"
                    onClick={() => void navigate({ to: "/mira", search: { new: true } })}
                >
                    New chat with Mira
                </Button>
            </div>
        );
    }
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
                    details={
                        <>
                            <ChatSpeakers
                                agent={speaker}
                                channel={room}
                                agents={agents}
                            />
                            <div className="@container/chat-tools flex min-w-36 flex-1 items-center gap-x-1 [&>div]:max-w-full">
                                <ChatModelControl
                                    controlRef={modelControl}
                                    key={lead}
                                    model={model}
                                    modelId={shown.model ?? null}
                                    settings={shown}
                                    active={false}
                                    resolved={false}
                                    archived={false}
                                    fresh={fresh}
                                    loading={catalog.isPending}
                                >
                                    {({ close }) => (
                                        <ChatSettings
                                            modelOnly
                                            destination={{ saveDraft }}
                                            settings={begin}
                                            models={catalog.data?.models ?? []}
                                            fresh={fresh}
                                            onClose={close}
                                        />
                                    )}
                                </ChatModelControl>
                                <ProviderQuota
                                    quotas={catalog.data?.quotas ?? []}
                                    provider={model?.provider}
                                    fresh={fresh}
                                />
                            </div>
                        </>
                    }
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
                                onSelect: onMemory,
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
                                <h2 className="max-w-full text-3xl font-semibold tracking-tight wrap-anywhere text-primary-50 sm:text-4xl">
                                    {heading}
                                </h2>
                                {room?.purpose && (
                                    <p className="max-w-prose text-sm wrap-anywhere text-primary-300">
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
                                welcome
                                onSettings={() => setShowSettings(true)}
                                onMemory={onMemory}
                                onAssignments={() => selectTab("assignments")}
                                onModel={() => modelControl.current?.open()}
                                to={speaker?.name ?? MIRA.name}
                                channel={room?.name}
                                voices={
                                    room && {
                                        leader: room.leader,
                                        members: room.members,
                                    }
                                }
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
                                    key={lead}
                                    id={conversationId}
                                    settings={begin}
                                    channelThread={Boolean(channel)}
                                    onSave={saveDraft}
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
