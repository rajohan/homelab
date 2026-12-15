import {
    miraDefaultChatSettings,
    type MiraReaction,
    type MiraWorkspaceRequest,
    type MiraWorkspaceTab,
} from "@homelab/contracts/mira";
import {
    Button,
    Card,
    DropdownMenu,
    ErrorNotice,
    LoadingState,
    type PopoverControl,
} from "@homelab/ui";
import { useInfiniteQuery, useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import {
    AlertCircle,
    Brain,
    Globe,
    Monitor,
    Network,
    RotateCcw,
    RotateCw,
    Settings2,
    X,
} from "lucide-react";
import {
    type ReactNode,
    useEffect,
    useEffectEvent,
    useRef,
    useState,
    useSyncExternalStore,
} from "react";

import { api } from "../../api/client";
import { useIdentityClient } from "../../identity/IdentityClientContext";
import { useLinkedDialogFocus } from "../../layout/useLinkedDialogFocus";
import { useOperation } from "../operations/useOperation";
import { MIRA } from "./agentAppearance";
import { AssignmentComposer } from "./AssignmentComposer";
import { AssignmentPanel } from "./AssignmentPanel";
import type { AttachmentPickerHandle } from "./AttachmentPicker";
import { ATTENTION_PRIORITY, type AttentionItem } from "./attention";
import { AttentionIcon } from "./AttentionIcon";
import { AttentionSlot } from "./AttentionSlot";
import { BrowserVerificationDialog } from "./BrowserVerificationDialog";
import { BrowserWorkspace } from "./BrowserWorkspace";
import { ChatChanges } from "./ChatChanges";
import { chatCommand, chatMessage } from "./chatCommands";
import { ChatComposer } from "./ChatComposer";
import { ChatContextMeter } from "./ChatContextMeter";
import { readChatDisplay, saveChatDisplay } from "./chatDisplay";
import { ChatHeader } from "./ChatHeader";
import { ChatModelControl } from "./ChatModelControl";
import { ChatPaneDivider } from "./ChatPaneDivider";
import { ChatSettings } from "./ChatSettings";
import { ChatSpeakers } from "./ChatSpeakers";
import { ChatTranscript } from "./ChatTranscript";
import { ChatWorkspacePanel } from "./ChatWorkspacePanel";
import { ComposerSurface } from "./ComposerSurface";
import { ComputerAccessDialog } from "./ComputerAccessDialog";
import { chatMessageSource } from "./desktopClient";
import { FileLibraryPicker } from "./FileLibraryPicker";
import { LiveChatActivity } from "./LiveChatActivity";
import { canSendMessage, MESSAGE_LIMIT, sendBlocked } from "./messageSend";
import { shownChoice } from "./modelChoices";
import { ProviderQuota } from "./ProviderQuota";
import { readChatUpdate } from "./readChatUpdate";
import { SourceTaskRefresh } from "./SourceTaskRefresh";
import { useAgents } from "./useAgents";
import { useBrowserAccess, useOpenChatBrowser } from "./useBrowserAccess";
import { useChannels } from "./useChannels";
import { useChatChanges } from "./useChatChanges";
import { useChatDraft } from "./useChatDraft";
import type { ChatgptConnectionState } from "./useChatgptConnection";
import { useChatModels } from "./useChatModels";
import { useComputerAttention } from "./useComputerAttention";
import { useConnectionAttention } from "./useConnectionAttention";
import { useConversationRead } from "./useConversationRead";
import { useMessageReactions } from "./useMessageReactions";
import { useRequestAttention } from "./useRequestAttention";
import { MiraVoiceConnection } from "./voiceConnection";
import { VoiceStatus } from "./VoiceStatus";

function onVisibilityChange(notify: () => void) {
    document.addEventListener("visibilitychange", notify);
    return () => document.removeEventListener("visibilitychange", notify);
}
const pageVisible = () => !document.hidden;
const NO_REACTIONS: readonly MiraReaction[] = [];

/**
 * Send durable messages, observe streamed text and stop or manage an owned conversation.
 * @returns A responsive chat panel with shared controls and viewport-bounded dialogs.
 */
export function ChatPanel({
    id,
    renderHistoryControl,
    connectionControl,
    auth,
    settingsOpen,
    initialBrowser,
    onBrowserClose,
    focusRequest,
    focusMessage,
    onMemory,
}: {
    readonly id: string;
    readonly initialBrowser: string | undefined;
    readonly onBrowserClose: () => void;
    readonly settingsOpen: boolean;
    readonly renderHistoryControl: (browserOpen: boolean) => ReactNode;
    readonly connectionControl: ReactNode;
    /** The operator's ChatGPT sign-in, which signs in from the attention slot. */
    readonly auth: ChatgptConnectionState;
    /** The message a link asked to show, revealed once it has loaded. */
    readonly focusRequest?: string | undefined;
    readonly focusMessage?: string | undefined;
    /** Open the Memory library. */
    readonly onMemory: () => void;
}) {
    const client = useQueryClient();
    const { text, attachments, setText, appendText, setAttachments, addFile, clear } =
        useChatDraft(id);
    const [display, setDisplay] = useState(readChatDisplay);
    const [uploading, setUploading] = useState(false);
    const composerFiles = useRef<AttachmentPickerHandle>(null);
    const modelControl = useRef<PopoverControl>(null);
    const [selectingFile, setSelectingFile] = useState(false);
    const [dialog, setDialog] = useState<"settings" | "computer">();
    const request = useRef<{ text: string; id: string } | null>(null);
    const navigate = useNavigate();
    const identity = useIdentityClient();
    const [voice] = useState(
        () =>
            new MiraVoiceConnection(id, identity, () => {
                void client.invalidateQueries({
                    queryKey: ["operations", "mira", "conversation", id],
                });
            })
    );
    const voiceState = useSyncExternalStore(voice.subscribe, voice.snapshot);
    const [expanded, setExpanded] = useState(false);
    const queryKey = ["operations", "mira", "conversation", id];
    const live = useChatChanges(id);
    const query = useQuery({
        queryKey,
        queryFn: ({ signal }) =>
            readChatUpdate(id, client.getQueryData(queryKey), signal),
        // With change notices the timer only covers what they do not report.
        refetchInterval: (current) => {
            const running =
                current.state.data?.run &&
                ["queued", "running"].includes(current.state.data.run.state);
            if (!running) return 5000;
            return live ? 3000 : 750;
        },
    });
    const latest = query.data;
    const archived = Boolean(latest?.conversation.archivedAt);
    const read = useConversationRead({
        id,
        ready: query.isFetchedAfterMount && query.isSuccess,
        archived,
        readThrough: latest?.conversation.readThrough,
        messages: latest?.messages,
    });
    const reactions = useMessageReactions(id, latest?.reactions ?? NO_REACTIONS);
    const browserQuery = useBrowserAccess(id);
    const openedByMira = latest?.tools?.find(
        (tool) => tool.tool === "mira_browser_open" && tool.state === "succeeded"
    )?.id;
    useEffect(() => {
        if (openedByMira)
            void client.invalidateQueries({
                queryKey: ["operations", "mira", "browser-access", id],
                exact: true,
            });
    }, [client, id, openedByMira]);
    const [selectedTab, setSelectedTab] = useState<MiraWorkspaceTab | undefined>(
        initialBrowser ? "browser" : undefined
    );
    const [presented, setPresented] = useState(false);
    const workspaceButton = useRef<HTMLButtonElement>(null);
    useLinkedDialogFocus(settingsOpen ? id : undefined, workspaceButton);
    const [viewingBrowser, setViewingBrowser] = useState(initialBrowser);
    const launch = useOpenChatBrowser(id, (grant) =>
        setViewingBrowser(
            grant.state === "closed" || grant.state === "unavailable"
                ? undefined
                : grant.id
        )
    );
    const visible = useSyncExternalStore(onVisibilityChange, pageVisible, () => true);
    const browser = browserQuery.data?.[0];
    const onBrowserList = useEffectEvent((latestGrant: typeof browser) => {
        if (
            selectedTab !== "browser" ||
            !viewingBrowser ||
            (latestGrant?.id === viewingBrowser &&
                latestGrant.state !== "stopping" &&
                latestGrant.state !== "closed") ||
            launch.isPending
        )
            return;
        setSelectedTab(undefined);
        setViewingBrowser(undefined);
        setPresented(false);
        onBrowserClose();
    });
    useEffect(() => {
        // Close only on a successful server read. A hidden pane or failed poll
        // says nothing about whether the host has actually released the grant.
        const cache = client.getQueryCache();
        const key = ["operations", "mira", "browser-access", id];
        const query = cache.find({ queryKey: key, exact: true });
        return cache.subscribe((event) => {
            if (
                event.type === "updated" &&
                event.query === query &&
                event.action.type === "success" &&
                !event.action.manual
            )
                onBrowserList(client.getQueryData<typeof browserQuery.data>(key)?.[0]);
        });
    }, [client, id]);
    function selectTab(tab: MiraWorkspaceTab) {
        setPresented(false);
        setSelectedTab(tab);
        if (tab !== "browser") return;
        if (browser && ["active", "held", "pending"].includes(browser.state))
            setViewingBrowser(browser.id);
        else if (!launch.isPending) launch.mutate(undefined);
    }
    const lastPresentation = useRef<string | null | undefined>(undefined);
    const present = useEffectEvent((request: MiraWorkspaceRequest) => {
        setPresented(true);
        if (request.tab === "browser") {
            setViewingBrowser(request.accessId);
            void client.invalidateQueries({
                queryKey: ["operations", "mira", "browser-access", id],
                exact: true,
            });
        }
        setSelectedTab(request.tab);
    });
    const workspaceRequest = latest?.run?.workspaceRequest;
    const loaded = Boolean(latest);
    const canPresent = visible && !archived && !query.isError;
    useEffect(() => {
        if (!loaded) return;
        const last = lastPresentation.current;
        if (last === undefined || !workspaceRequest) {
            lastPresentation.current = workspaceRequest?.id ?? null;
            return;
        }
        if (last === workspaceRequest.id || !canPresent) return;
        // On small screens the workspace replaces the chat. Wait for any modal
        // (including portals owned by the history, file and approval controls).
        function show(request: MiraWorkspaceRequest) {
            present(request);
            lastPresentation.current = request.id;
        }
        const blocked = () => document.querySelector('[aria-modal="true"]');
        if (!blocked()) {
            show(workspaceRequest);
            return;
        }
        const observer = new MutationObserver(() => {
            if (blocked()) return;
            observer.disconnect();
            show(workspaceRequest);
        });
        observer.observe(document.body, { childList: true, subtree: true });
        return () => observer.disconnect();
    }, [loaded, workspaceRequest, canPresent]);
    function hideTabs() {
        setPresented(false);
        setSelectedTab(undefined);
        requestAnimationFrame(() =>
            workspaceButton.current?.focus({ preventScroll: true })
        );
        setViewingBrowser(undefined);
        onBrowserClose();
    }
    const fitBrowser = useRef<((finished: boolean) => void) | null>(null);
    const openBrowser =
        selectedTab === "browser" &&
        visible &&
        browser &&
        browser.id === viewingBrowser &&
        (browser.state === "active" || browser.state === "held")
            ? browser
            : undefined;
    useEffect(() => {
        if (latest?.messages && !archived) voice.messages(latest.messages);
    }, [voice, latest?.messages, archived]);
    useEffect(() => {
        if (archived) return;
        voice.mount();
        return () => voice.destroy();
    }, [voice, archived]);
    const history = useInfiniteQuery({
        queryKey: ["operations", "mira", "conversation-history", id, latest?.nextCursor],
        initialPageParam: latest?.nextCursor as string | undefined,
        enabled: expanded && !!latest?.nextCursor,
        queryFn: ({ pageParam, signal }) =>
            api.mira.conversations.read.query({ id, before: pageParam }, { signal }),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        staleTime: Infinity,
        refetchOnWindowFocus: false,
        refetchOnReconnect: false,
    });
    const catalog = useChatModels();
    const agents = useAgents();
    const channels = useChannels();
    const send = useOperation(async (_input: undefined, signal) => {
        const contentKey = JSON.stringify({
            text,
            attachmentIds: attachments.map((file) => file.id),
        });
        if (request.current?.text !== contentKey)
            request.current = { text: contentKey, id: crypto.randomUUID() };
        const source = await chatMessageSource(signal);
        await api.mira.conversations.send.mutate(
            {
                ...source,
                conversationId: id,
                requestId: request.current.id,
                ...chatMessage(text),
                attachmentIds: attachments.map((file) => file.id),
            },
            { signal }
        );
        clear();
        request.current = null;
        read.sent();
    });
    const cancel = useOperation((runId: string) =>
        api.mira.runs.cancel.mutate({ id: runId })
    );
    const active = ["queued", "running"].includes(latest?.run?.state ?? "");

    const paneOpen = Boolean(selectedTab && (selectedTab !== "browser" || !archived));
    const browserError =
        launch.error ??
        browserQuery.error ??
        (viewingBrowser && browser?.state === "unavailable"
            ? new Error(
                  "The browser is unavailable. Check the browser integration and try again."
              )
            : null);
    const run = latest?.run ?? null;
    const connections = useConnectionAttention(auth);
    const requests = useRequestAttention({
        conversationId: id,
        agents: agents.data,
        request: focusRequest,
    });
    const computer = useComputerAttention(
        run,
        run?.state === "running" &&
            !run.cancelRequested &&
            (latest?.tools ?? []).some(
                (tool) => tool.tool === "mira_computer_wait" && tool.state === "running"
            ),
        () => setDialog("computer")
    );
    const failed = cancel.error ?? reactions.error;
    const steerable = run?.manual === true && !run.automationId;
    // Try again sends the draft as Send would, so it waits for what Send waits for.
    const sendable = canSendMessage({
        text,
        uploading,
        sending: send.isPending,
        blocked:
            (Boolean(chatCommand(text)) && (active || !!run?.taskId)) ||
            sendBlocked({
                active,
                steerable,
                stopping: run?.cancelRequested ?? false,
                stopPending: cancel.isPending,
            }),
    });
    const failures: AttentionItem[] = [];
    if (send.error)
        failures.push({
            id: "failed:send",
            priority: ATTENTION_PRIORITY.failed,
            title: "Message not sent",
            line: send.error.message,
            picture: <AttentionIcon icon={AlertCircle} tone="danger" />,
            body: <ErrorNotice error={send.error} />,
            actions: [
                {
                    label: "Dismiss",
                    icon: X,
                    variant: "secondary",
                    onClick: () => send.reset(),
                },
                {
                    label: "Try again",
                    icon: RotateCcw,
                    disabled: !sendable,
                    onClick: () => send.mutate(undefined),
                },
            ],
        });
    if (latest && query.error)
        failures.push({
            id: "failed:refresh",
            priority: ATTENTION_PRIORITY.failed,
            title: "Chat may be out of date",
            line: "Could not refresh this chat. Retrying automatically.",
            picture: <AttentionIcon icon={AlertCircle} tone="warning" />,
            body: <ErrorNotice error={query.error} />,
            actions: [
                {
                    label: "Try again",
                    icon: RotateCcw,
                    busy: query.isFetching,
                    onClick: () => void query.refetch(),
                },
            ],
        });
    if (failed)
        failures.push({
            id: "failed:action",
            priority: ATTENTION_PRIORITY.failed,
            title: "Action failed",
            line: failed.message,
            picture: <AttentionIcon icon={AlertCircle} tone="danger" />,
            body: <ErrorNotice error={failed} />,
            actions: [
                {
                    label: "Dismiss",
                    icon: X,
                    onClick: () => {
                        cancel.reset();
                        reactions.reset();
                    },
                },
            ],
        });
    const waiting = [...connections, ...failures, ...computer, ...requests.items];
    const attention = <AttentionSlot items={waiting} preferred={focusRequest} />;
    if (query.isPending)
        return (
            <Card>
                <LoadingState label="Loading conversation…" />
            </Card>
        );
    if (!latest)
        return (
            <Card>
                <ErrorNotice error={query.error} />
            </Card>
        );
    const { conversation } = latest;
    // An assignment's conversation shows its request under the name of whoever gave it,
    // and takes no messages.
    const asker = conversation.assignment && (conversation.assignment.by ?? MIRA.name);
    // Older pages are prepended; the live first page wins if page boundaries overlap.
    const messages = [
        ...new Map(
            [
                ...(history.data?.pages.toReversed().flatMap((page) => page.messages) ??
                    []),
                ...latest.messages,
            ].map((message) => [
                message.id,
                asker && message.role === "user" && !message.sender
                    ? { ...message, sender: asker }
                    : message,
            ])
        ).values(),
    ];
    // Only a finished reply that is still the last word suggests what to send next.
    const last = messages.at(-1);
    const suggestion =
        !active && last?.role === "assistant" && last.suggestion
            ? { id: last.id, text: last.suggestion }
            : undefined;
    const stored = conversation.settings ?? miraDefaultChatSettings;
    const agent = agents.data?.find((entry) => entry.id === stored.agent);
    const channel = channels.data?.find((entry) => entry.id === conversation.channelId);
    // A run takes the agent's model and thinking level, or the default model with Mira's
    // default thinking level, when the conversation chose neither.
    const runSettings = active && run ? run : shownChoice(stored, agent, catalog.data);
    const modelId =
        runSettings.model ??
        catalog.data?.defaultModel ??
        catalog.data?.models.find((model) => model.isDefault)?.model ??
        null;
    const selectedModel = catalog.data?.models.find((model) => model.model === modelId);
    const fresh = !catalog.isError && !!catalog.data?.fresh;
    const supportsImages = Boolean(
        catalog.data?.fresh && selectedModel?.inputModalities.includes("image")
    );
    let browserPane: ReactNode = <LoadingState label="Connecting to browser…" />;
    if (openBrowser) {
        browserPane = (
            <BrowserWorkspace
                key={openBrowser.id}
                fitOnResize={fitBrowser}
                focusOnOpen={!presented}
                access={openBrowser}
                onClose={hideTabs}
                addToChat={
                    conversation.archivedAt || asker
                        ? null
                        : (file, note) => {
                              // The picture goes the way a dropped file does. Its words
                              // join the draft, which the operator sends when ready.
                              if (!composerFiles.current?.add([file])) return false;
                              appendText(note, MESSAGE_LIMIT);
                              return true;
                          }
                }
            />
        );
    } else if (browserError || (launch.isSuccess && !viewingBrowser)) {
        browserPane = (
            <div className="grid gap-3 p-4">
                <ErrorNotice
                    error={browserError ?? new Error("The browser is unavailable.")}
                />
                <Button
                    icon={RotateCw}
                    variant="secondary"
                    className="justify-self-start"
                    onClick={() => selectTab("browser")}
                >
                    Try again
                </Button>
            </div>
        );
    }
    return (
        <>
            <section
                id={"chat-pane-" + id}
                aria-label="Chat"
                className={`min-h-0 min-w-0 flex-col overflow-hidden ${paneOpen ? "chat-split:flex chat-split:flex-[0_0_var(--chat-share,40%)] hidden" : "flex flex-1"}`}
            >
                <ChatHeader
                    title={conversation.title}
                    historyControl={renderHistoryControl(paneOpen)}
                    details={
                        <>
                            <ChatSpeakers
                                agent={agent}
                                channel={channel}
                                agents={agents.data}
                            />
                            {/* Model, context and quota measure the room left to them, so they
                                drop their words before the row would wrap. */}
                            <div className="@container/chat-tools flex min-w-36 flex-1 items-center gap-x-1 [&>div]:max-w-full">
                                <ChatModelControl
                                    controlRef={modelControl}
                                    model={selectedModel}
                                    modelId={modelId}
                                    settings={runSettings}
                                    active={active}
                                    resolved={active && run?.settingsResolved === true}
                                    archived={archived}
                                    fresh={fresh}
                                    loading={catalog.isPending}
                                >
                                    {({ close }) => (
                                        <ChatSettings
                                            modelOnly
                                            destination={{
                                                id,
                                                version: conversation.version,
                                            }}
                                            settings={stored}
                                            models={catalog.data?.models ?? []}
                                            fresh={fresh}
                                            onClose={close}
                                        />
                                    )}
                                </ChatModelControl>
                                <ChatContextMeter context={latest?.context} />
                                <ProviderQuota
                                    quotas={catalog.data?.quotas ?? []}
                                    provider={selectedModel?.provider}
                                    fresh={fresh}
                                />
                            </div>
                        </>
                    }
                >
                    {connectionControl}
                    <DropdownMenu
                        triggerRef={workspaceButton}
                        label="Conversation actions"
                        actions={[
                            {
                                id: "browser",
                                label: "Browser",
                                icon: Globe,
                                disabled: archived,
                                onSelect: () => selectTab("browser"),
                            },
                            {
                                id: "assignments",
                                label: "Assignments",
                                icon: Network,
                                onSelect: () => selectTab("assignments"),
                            },
                            {
                                id: "settings",
                                label: "Chat settings",
                                icon: Settings2,
                                disabled: archived,
                                onSelect: () => setDialog("settings"),
                            },
                            {
                                id: "computer",
                                label: "Computer access",
                                icon: Monitor,
                                onSelect: () => setDialog("computer"),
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
                {!archived && (
                    <VoiceStatus
                        voice={voice}
                        error={[voiceState.error, voiceState.deliveryError]
                            .filter(Boolean)
                            .join(" ")}
                        pending={voiceState.pending}
                        returnFocus={workspaceButton}
                    />
                )}
                <div className="flex min-h-0 flex-1 flex-col overflow-clip">
                    <ChatTranscript
                        agents={agents.data}
                        key={`transcript:${id}`}
                        to={agent?.name ?? MIRA.name}
                        channel={channel?.name}
                        messages={messages}
                        reactions={reactions.shown}
                        onReact={conversation.archivedAt ? undefined : reactions.toggle}
                        newFrom={read.newFrom}
                        onEndInView={read.onEndInView}
                        onReaderScroll={read.onScrolled}
                        focus={focusMessage}
                        onReadAloud={
                            conversation.archivedAt
                                ? undefined
                                : (message) => voice.read(message)
                        }
                        readingId={voiceState.readingId}
                        continuation={{
                            hasMore: history.data
                                ? history.hasNextPage
                                : !!latest.nextCursor,
                            loading: history.isFetching,
                            error: history.error ?? undefined,
                            onLoadMore: () => {
                                if (history.isError) void history.refetch();
                                else {
                                    setExpanded(true);
                                    if (history.data) void history.fetchNextPage();
                                }
                            },
                        }}
                        activity={
                            <div className="grid min-w-0 gap-2 empty:hidden">
                                <LiveChatActivity
                                    conversationId={id}
                                    run={run}
                                    display={display}
                                />
                                {display.showFiles && (
                                    <ChatChanges conversationId={id} active={active} />
                                )}
                            </div>
                        }
                    />
                    {run?.taskId && !active && !conversation.archivedAt && (
                        <div className="max-h-[32dvh] shrink-0 overflow-y-auto">
                            <SourceTaskRefresh id={run.taskId} />
                        </div>
                    )}
                    {conversation.archivedAt || asker ? (
                        <div className="chat-column min-h-0 overflow-y-auto pt-1 pb-[max(0.5rem,env(safe-area-inset-bottom))] empty:hidden sm:pb-4">
                            {asker && !conversation.archivedAt ? (
                                <AssignmentComposer
                                    asker={asker}
                                    attention={waiting.length > 0 && attention}
                                    stop={
                                        active && run
                                            ? {
                                                  stopping: run.cancelRequested,
                                                  pending: cancel.isPending,
                                                  onStop: () => cancel.mutate(run.id),
                                              }
                                            : undefined
                                    }
                                />
                            ) : (
                                waiting.length > 0 && (
                                    <ComposerSurface attention={attention} />
                                )
                            )}
                        </div>
                    ) : (
                        <ChatComposer
                            to={agent?.name ?? MIRA.name}
                            working={run?.agent ?? undefined}
                            channel={channel?.name}
                            voices={
                                channel && {
                                    leader: agent?.id ?? null,
                                    members: channel.members,
                                }
                            }
                            voice={voice}
                            transcript={
                                voiceState.microphone && !voiceState.paused
                                    ? voiceState.transcript
                                    : ""
                            }
                            text={text}
                            onText={setText}
                            attachments={attachments}
                            onAttachments={setAttachments}
                            files={composerFiles}
                            uploading={uploading}
                            onUploading={setUploading}
                            sending={send.isPending}
                            active={Boolean(active)}
                            steerable={steerable}
                            stopping={run?.cancelRequested ?? false}
                            stopPending={cancel.isPending}
                            onStop={() => {
                                if (run) cancel.mutate(run.id);
                            }}
                            onSend={() => send.mutateAsync(undefined)}
                            onSettings={() => setDialog("settings")}
                            onModel={() => modelControl.current?.open()}
                            onMemory={onMemory}
                            onAssignments={() => selectTab("assignments")}
                            taskId={run?.taskId ?? undefined}
                            onBrowse={() => setSelectingFile(true)}
                            suggestion={suggestion}
                            attention={attention}
                        />
                    )}
                </div>
                {requests.dialog}
                {selectingFile && (
                    <FileLibraryPicker
                        attached={attachments.length}
                        onAttach={addFile}
                        onClose={() => setSelectingFile(false)}
                    />
                )}
                {dialog === "computer" && (
                    <ComputerAccessDialog
                        key={run?.id ?? "no-run"}
                        run={run}
                        supportsImages={supportsImages}
                        onClose={() => setDialog(undefined)}
                    />
                )}
                {!archived && (dialog === "settings" || settingsOpen) && (
                    <ChatSettings
                        voice={voice}
                        destination={{ id, version: conversation.version }}
                        settings={stored}
                        models={catalog.data?.models ?? []}
                        fresh={fresh}
                        display={display}
                        onDisplayChange={(next) => {
                            setDisplay(next);
                            saveChatDisplay(next);
                        }}
                        onClose={() => {
                            setDialog(undefined);
                            if (settingsOpen)
                                void navigate({
                                    to: "/mira/$conversationId",
                                    params: { conversationId: id },
                                    search: {},
                                    resetScroll: false,
                                    replace: true,
                                });
                        }}
                    />
                )}
            </section>
            {!openBrowser && !browserQuery.isError && browser?.verification && (
                <BrowserVerificationDialog
                    key={browser.verification}
                    id={browser.verification}
                />
            )}
            {paneOpen && selectedTab && (
                <>
                    <ChatPaneDivider
                        controls={"chat-pane-" + id}
                        onResize={(finished) => fitBrowser.current?.(finished)}
                    />
                    <ChatWorkspacePanel
                        id={id}
                        selected={selectedTab}
                        focusOnOpen={!presented}
                        hasOwnHeader={selectedTab === "browser" && Boolean(openBrowser)}
                        onClose={hideTabs}
                    >
                        {selectedTab === "browser" ? (
                            browserPane
                        ) : (
                            <AssignmentPanel
                                agents={agents.data}
                                currentFlows={run?.flows}
                                onDiscuss={undefined}
                                conversationId={id}
                                active={active}
                                runId={run?.id}
                                models={catalog.data?.models ?? []}
                            />
                        )}
                    </ChatWorkspacePanel>
                </>
            )}
        </>
    );
}
