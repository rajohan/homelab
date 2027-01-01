import {
    miraDefaultChatSettings,
    type MiraReaction,
    type MiraWorkspaceRequest,
    type MiraWorkspaceTab,
} from "@homelab/contracts/mira";
import {
    Card,
    DropdownMenu,
    ErrorNotice,
    LoadingState,
    type MarkdownFieldHandle,
    type PopoverControl,
    QueryStatus,
    RetryNotice,
} from "@homelab/ui";
import { useInfiniteQuery, useQuery, useQueryClient } from "@tanstack/react-query";
import { Navigate, useNavigate } from "@tanstack/react-router";
import {
    AlertCircle,
    Brain,
    GitPullRequest,
    Globe,
    Network,
    RotateCcw,
    Settings2,
    X,
} from "lucide-react";
import {
    type ReactNode,
    useContext,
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
import { CallButton } from "./call/CallButton";
import { CallContext } from "./call/callContext";
import { CallPanel } from "./call/CallPanel";
import { chatCommand, chatMessage } from "./chatCommands";
import { ChatComposer } from "./ChatComposer";
import { ChatContextMeter } from "./ChatContextMeter";
import { readChatDisplay } from "./chatDisplay";
import { ChatHeader } from "./ChatHeader";
import { ChatModelControl } from "./ChatModelControl";
import { ChatModelForm } from "./ChatModelForm";
import { ChatObservation } from "./ChatObservation";
import { ChatPaneDivider } from "./ChatPaneDivider";
import { ChatSettings } from "./ChatSettings";
import { ChatSpeakers } from "./ChatSpeakers";
import { ChatTranscript } from "./ChatTranscript";
import { ChatWork } from "./ChatWork";
import { ChatWorkspacePanel } from "./ChatWorkspacePanel";
import { ComposerSurface } from "./ComposerSurface";
import { ComputerControl } from "./ComputerControl";
import { chatMessageSource } from "./desktopClient";
import { FileLibraryPicker } from "./FileLibraryPicker";
import { GitPanel } from "./GitPanel";
import { canSendMessage, MESSAGE_LIMIT, sendBlocked } from "./messageSend";
import { modelEntry, modelName, shownChoice } from "./modelChoices";
import { ProviderQuota } from "./ProviderQuota";
import { readChatUpdate } from "./readChatUpdate";
import { SourceTaskRefresh } from "./SourceTaskRefresh";
import { useBrowserAccess, useOpenChatBrowser } from "./useBrowserAccess";
import { useChannels } from "./useChannels";
import { useChatChanges } from "./useChatChanges";
import { useChatDraft } from "./useChatDraft";
import type { ChatgptConnectionState } from "./useChatgptConnection";
import { useComputerAccess } from "./useComputerAccess";
import { useConnectionAttention } from "./useConnectionAttention";
import { useConversationRead } from "./useConversationRead";
import { useMessageReactions } from "./useMessageReactions";
import { useRequestAttention } from "./useRequestAttention";
import { useWorkChoices } from "./useWorkChoices";
import { MiraVoiceConnection } from "./voiceConnection";
import { voiceModels } from "./voiceModels";
import { VoiceStatus } from "./VoiceStatus";

function onVisibilityChange(notify: () => void) {
    document.addEventListener("visibilitychange", notify);
    return () => document.removeEventListener("visibilitychange", notify);
}
const pageVisible = () => !document.hidden;
const NO_REACTIONS: readonly MiraReaction[] = [];

const withoutCall = () => () => {};

/**
 * Send durable messages, observe streamed text and stop or manage an owned conversation.
 * @returns A responsive chat panel with shared controls and viewport-bounded dialogs.
 */
export function ChatPanel({
    id,
    compact = false,
    renderHistoryControl,
    connectionControl,
    auth,
    settingsOpen,
    initialBrowser,
    onBrowserClose,
    focusMessage,
    focusRequest,
    onMemory,
}: {
    readonly id: string;
    readonly compact?: boolean;
    readonly initialBrowser: string | undefined;
    readonly onBrowserClose: () => void;
    readonly settingsOpen: boolean;
    readonly renderHistoryControl: (browserOpen: boolean) => ReactNode;
    readonly connectionControl: ReactNode;
    /** The operator's ChatGPT sign-in, which signs in from the attention slot. */
    readonly auth: ChatgptConnectionState;
    /** The message a link asked to show, revealed once it has loaded. */
    readonly focusMessage?: string | undefined;
    /** The outstanding decision selected from Overview or Activity. */
    readonly focusRequest?: string | undefined;
    /** Open the Memory library. */
    readonly onMemory: () => void;
}) {
    const client = useQueryClient();
    const {
        text,
        attachments,
        target,
        review,
        setReview,
        setTarget,
        setText,
        appendText,
        setAttachments,
        addFile,
        clear,
    } = useChatDraft(id);
    const [display, setDisplay] = useState(readChatDisplay);
    const [uploading, setUploading] = useState(false);
    const messageField = useRef<MarkdownFieldHandle>(null);
    const composerFiles = useRef<AttachmentPickerHandle>(null);
    const modelControl = useRef<PopoverControl>(null);
    const [selectingFile, setSelectingFile] = useState(false);
    const [editingChat, setEditingChat] = useState(false);
    const request = useRef<{ text: string; id: string } | null>(null);
    const navigate = useNavigate();
    const identity = useIdentityClient();
    const { call } = useContext(CallContext);
    const callCard = useSyncExternalStore(call?.subscribe ?? withoutCall, () =>
        call?.id === id && !compact ? call.snapshot().card : undefined
    );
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
    const speakingVoice = useQuery({ ...voiceModels, enabled: !archived }).data?.voice;
    useEffect(() => {
        if (speakingVoice)
            voice.selectVoice({ model: voice.snapshot().model, voice: speakingVoice });
    }, [speakingVoice, voice]);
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
    const assignmentsButton = useRef<HTMLButtonElement>(null);
    const gitTrigger = useRef<HTMLButtonElement>(null);
    useLinkedDialogFocus(settingsOpen ? id : undefined, workspaceButton);
    const [viewingBrowser, setViewingBrowser] = useState(initialBrowser);
    const [browserLink, setBrowserLink] = useState<{
        href: string;
        until: number;
    } | null>(null);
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
        setBrowserLink(null);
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
    function selectTab(tab: MiraWorkspaceTab, href?: string) {
        setBrowserLink(href ? { href, until: Date.now() + 30_000 } : null);
        setPresented(false);
        setSelectedTab(tab);
        if (tab !== "browser") return;
        if (browser && ["active", "held", "pending"].includes(browser.state))
            setViewingBrowser(browser.id);
        else if (!launch.isPending) launch.mutate(undefined);
    }
    const lastPresentation = useRef<string | null | undefined>(undefined);
    const present = useEffectEvent((request: MiraWorkspaceRequest) => {
        setBrowserLink(null);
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
    const canPresent = !compact && visible && !archived && !query.isError;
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
        const blocked = () => document.querySelector('dialog[open], [aria-modal="true"]');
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
        setBrowserLink(null);
        setPresented(false);
        setSelectedTab(undefined);
        requestAnimationFrame(() => {
            let target = workspaceButton.current;
            if (selectedTab === "assignments" && assignmentsButton.current)
                target = assignmentsButton.current;
            if (selectedTab === "git" && gitTrigger.current?.isConnected)
                target = gitTrigger.current;
            target?.focus({ preventScroll: true });
        });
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
        if (archived || call) return;
        voice.mount();
        return () => voice.destroy();
    }, [voice, archived, call]);
    const audibleMessages = archived || call ? undefined : latest?.messages;
    useEffect(() => {
        voice.messages(audibleMessages);
    }, [voice, audibleMessages]);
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
    const choices = useWorkChoices();
    const { agents, catalog, fresh } = choices;
    const channels = useChannels();
    const send = useOperation(async (_input: undefined, signal) => {
        const contentKey = JSON.stringify({
            text,
            target,
            followUp: review?.target,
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
                ...(target && { target }),
                ...(review && { followUp: review.target }),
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
        spoken: callCard,
    });
    const sharing = useComputerAccess(run);
    const previews = visible &&
        !archived &&
        !query.isError &&
        display.showActivity &&
        run?.state === "running" &&
        !run.cancelRequested &&
        !cancel.isPending && (
            <div className="mb-2 flex flex-wrap gap-2 empty:hidden">
                {sharing.fresh &&
                    !sharing.stop.isPending &&
                    sharing.access?.state === "active" && (
                        <ChatObservation
                            key={`computer:${run.id}:${sharing.access.id}`}
                            conversationId={id}
                            runId={run.id}
                            accessId={sharing.access.id}
                        />
                    )}
                {selectedTab !== "browser" &&
                    browserQuery.isSuccess &&
                    browser?.state === "active" &&
                    browser.runId === run.id &&
                    !browser.verification && (
                        <ChatObservation
                            key={`browser:${run.id}:${browser.id}`}
                            conversationId={id}
                            runId={run.id}
                            accessId={browser.id}
                            onOpen={() => selectTab("browser")}
                        />
                    )}
            </div>
        );
    const failed = cancel.error ?? reactions.error ?? sharing.stop.error;
    const steerable = run?.manual === true && !run.automationId;
    const step = target && run?.activity?.plan?.[target.step.number - 1];
    const canGuide =
        steerable &&
        run?.state === "running" &&
        !run.cancelRequested &&
        !cancel.isPending;
    let stepWarning: string | undefined;
    if (target && attachments.length > 0)
        stepWarning = "Remove the attachments or the step reference to send.";
    if (
        target &&
        (!canGuide ||
            run?.id !== target.runId ||
            step?.step !== target.step.label ||
            step.status === "completed")
    )
        stepWarning =
            "This step changed or ended. Choose another step or remove the reference.";
    const referenced = run?.flows?.find((item) => item.id === review?.target.id);
    let reviewWarning: string | undefined;
    if (
        review &&
        (active ||
            run?.id !== review.target.runId ||
            referenced?.round !== review.target.round ||
            referenced.current !== review.target.current ||
            !["blocked", "interrupted"].includes(referenced.state))
    )
        reviewWarning =
            "This review changed. Check the latest findings or remove this reference.";
    else if (review && chatCommand(text)?.goal)
        reviewWarning = "Remove the review reference before starting a new goal.";
    // Try again sends the draft as Send would, so it waits for what Send waits for.
    const sendable = canSendMessage({
        text,
        uploading,
        sending: send.isPending,
        blocked:
            !!stepWarning ||
            !!reviewWarning ||
            (Boolean(chatCommand(text)) && (active || !!run?.taskId || !!target)) ||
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
    const waiting = [...connections, ...failures, ...requests.items];
    const attention = <AttentionSlot items={waiting} preferred={focusRequest} />;

    const callBar = !compact && call?.id === id && <CallPanel call={call} />;
    if (!latest)
        return (
            <div className="flex min-h-0 min-w-0 flex-1 flex-col">
                {callBar}
                <Card>
                    <QueryStatus query={query} label="Loading conversation…" />
                </Card>
            </div>
        );
    const { conversation } = latest;
    // An assignment's conversation shows its request under the name of whoever gave it,
    // and takes no messages.
    const asker = conversation.assignment && (conversation.assignment.by ?? MIRA.name);
    const discuss =
        !active && run && !send.isPending && !archived && !asker
            ? (flowId: string) => {
                  const flow = run.flows?.find((item) => item.id === flowId);
                  const step = flow?.steps[flow.current];
                  if (!flow || !step || !["blocked", "interrupted"].includes(flow.state))
                      return;
                  setReview({
                      target: {
                          runId: run.id,
                          id: flow.id,
                          round: flow.round,
                          current: flow.current,
                      },
                      reference: {
                          id: flow.id,
                          name: flow.name,
                          agent: step.agent,
                          round: flow.round,
                          message: flow.message,
                          findings: flow.findings,
                      },
                  });
                  if (selectedTab === "assignments") {
                      setPresented(false);
                      setSelectedTab(undefined);
                  }
                  requestAnimationFrame(() => messageField.current?.focus());
              }
            : undefined;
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
    const selectedModel = modelEntry(catalog.data?.models, modelId);
    let browserPane: ReactNode = <LoadingState label="Connecting to browser…" />;
    if (openBrowser) {
        browserPane = (
            <BrowserWorkspace
                key={openBrowser.id}
                takeBrowserLink={
                    browserLink
                        ? () => {
                              setBrowserLink(null);
                              return Date.now() < browserLink.until
                                  ? browserLink.href
                                  : null;
                          }
                        : undefined
                }
                fitOnResize={fitBrowser}
                focusOnOpen={!presented}
                access={openBrowser}
                switchToPc={(offer) => {
                    setBrowserLink(null);
                    return launch.mutateAsync(offer);
                }}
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
            <div className="p-4">
                <RetryNotice busy={launch.isPending} onRetry={() => selectTab("browser")}>
                    <ErrorNotice
                        error={browserError ?? new Error("The browser is unavailable.")}
                    />
                </RetryNotice>
            </div>
        );
    }
    const panels = (
        <>
            {/* Consume the selection once resolved or dismissed. The same link
                can then reopen the card after it was minimized or switched. */}
            {focusRequest && requests.handled === focusRequest && (
                <Navigate
                    to="/mira/$conversationId"
                    params={{ conversationId: id }}
                    search={{
                        ...(focusMessage && { message: focusMessage }),
                        ...(settingsOpen && { settings: true }),
                    }}
                    hash
                    replace
                    resetScroll={false}
                    hashScrollIntoView={false}
                />
            )}
            <section
                id={"chat-pane-" + id}
                aria-label="Chat"
                className={`min-h-0 min-w-0 flex-col overflow-hidden ${paneOpen ? "chat-split:flex chat-split:flex-[0_0_var(--chat-share,40%)] hidden" : "flex flex-1"}`}
            >
                <ChatHeader
                    compact={compact}
                    title={conversation.title}
                    historyControl={renderHistoryControl(paneOpen)}
                    speakers={
                        <ChatSpeakers
                            agent={agent}
                            channel={channel}
                            agents={agents.data}
                        />
                    }
                    tools={
                        <>
                            <ChatModelControl
                                controlRef={modelControl}
                                model={selectedModel}
                                modelId={modelId}
                                partner={
                                    runSettings.collaborationModel &&
                                    runSettings.collaborationModel !== modelId
                                        ? modelName(
                                              catalog.data?.models,
                                              runSettings.collaborationModel
                                          )
                                        : undefined
                                }
                                settings={runSettings}
                                active={active}
                                resolved={active && run?.settingsResolved === true}
                                archived={archived}
                                fresh={fresh}
                                loading={catalog.isPending}
                            >
                                {({ close }) => (
                                    <ChatModelForm
                                        destination={{
                                            id,
                                            version: conversation.version,
                                        }}
                                        settings={stored}
                                        choices={choices}
                                        onClose={close}
                                    />
                                )}
                            </ChatModelControl>
                            <ChatContextMeter context={latest?.context} runId={run?.id} />
                            <ProviderQuota
                                quotas={catalog.data?.quotas ?? []}
                                provider={selectedModel?.provider}
                                fresh={fresh}
                            />
                            <ComputerControl sharing={sharing} />
                        </>
                    }
                >
                    {conversation.hasAssignments && (
                        <button
                            ref={assignmentsButton}
                            type="button"
                            aria-expanded={selectedTab === "assignments"}
                            aria-controls={
                                selectedTab === "assignments"
                                    ? "chat-workspace-" + id
                                    : undefined
                            }
                            aria-label="Assignments"
                            title="Assignments"
                            className="inline-flex min-h-11 min-w-11 cursor-pointer items-center justify-center gap-1.5 rounded-xl px-2 text-xs font-medium text-accent-300 hover:bg-white/8 focus-visible:outline-2 focus-visible:outline-accent-300 aria-expanded:bg-accent-400/15 @min-[34rem]/chat-header:min-h-9 @min-[34rem]/chat-header:bg-accent-400/10 @min-[34rem]/chat-header:px-3 @min-[34rem]/chat-header:hover:bg-accent-400/20"
                            onClick={() =>
                                selectedTab === "assignments"
                                    ? hideTabs()
                                    : selectTab("assignments")
                            }
                        >
                            <Network size={16} aria-hidden="true" />
                            <span className="chat-header-caption hidden @min-[34rem]/chat-header:inline">
                                Assignments
                            </span>
                        </button>
                    )}
                    {!archived && !asker && (
                        <CallButton
                            chat={{ id, title: conversation.title }}
                            disabled={uploading || send.isPending}
                        />
                    )}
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
                                id: "git",
                                label: "Git",
                                icon: GitPullRequest,
                                onSelect: () => {
                                    gitTrigger.current = null;
                                    selectTab("git");
                                },
                            },
                            ...(conversation.hasAssignments
                                ? []
                                : [
                                      {
                                          id: "assignments",
                                          label: "Assignments",
                                          icon: Network,
                                          onSelect: () => selectTab("assignments"),
                                      },
                                  ]),
                            {
                                id: "settings",
                                label: "Chat settings",
                                icon: Settings2,
                                disabled: archived,
                                onSelect: () => setEditingChat(true),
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
                {!paneOpen && callBar}
                {!archived && !call && (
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
                        onBrowserLink={
                            archived ? undefined : (href) => selectTab("browser", href)
                        }
                        agents={agents.data}
                        key={`transcript:${id}`}
                        to={agent?.name ?? MIRA.name}
                        channel={channel?.name}
                        messages={messages}
                        call={!archived && call?.id === id ? call : undefined}
                        reactions={reactions.shown}
                        onReact={conversation.archivedAt ? undefined : reactions.toggle}
                        newFrom={read.newFrom}
                        onEndInView={read.onEndInView}
                        onReaderScroll={read.onScrolled}
                        focus={focusMessage}
                        onReadAloud={
                            conversation.archivedAt || call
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
                            <>
                                {previews}
                                <ChatWork
                                    id={id}
                                    run={run}
                                    display={
                                        compact
                                            ? { ...display, showFiles: false }
                                            : display
                                    }
                                    hasGit={!!conversation.hasGit}
                                    gitOpen={selectedTab === "git"}
                                    onGit={(button) => {
                                        gitTrigger.current = button;
                                        if (selectedTab === "git") hideTabs();
                                        else selectTab("git");
                                    }}
                                    steps={{
                                        agents: agents.data,
                                        selected:
                                            target?.runId === run?.id
                                                ? target?.step
                                                : undefined,
                                        onGuide:
                                            canGuide &&
                                            run &&
                                            !send.isPending &&
                                            !archived &&
                                            !asker
                                                ? (step) => {
                                                      setTarget({ runId: run.id, step });
                                                      messageField.current?.focus();
                                                  }
                                                : undefined,
                                        guidance: active
                                            ? latest.messages.findLast(
                                                  (message) =>
                                                      message.delivery?.runId ===
                                                          run?.id &&
                                                      !!message.delivery &&
                                                      message.delivery.state !==
                                                          "continued" &&
                                                      message.delivery.state !== "stopped"
                                              )
                                            : undefined,
                                        onDiscuss: discuss,
                                        discussing: review?.target.id,
                                    }}
                                />
                            </>
                        }
                    />

                    {run?.taskId && !active && !conversation.archivedAt && (
                        <div className="max-h-[32dvh] shrink-0 overflow-y-auto">
                            <SourceTaskRefresh id={run.taskId} />
                        </div>
                    )}
                    {conversation.archivedAt || asker ? (
                        <div className="chat-column min-h-0 overflow-y-auto pt-1 pb-[max(0.5rem,env(safe-area-inset-bottom))] empty:hidden sm:pb-4">
                            {asker && conversation.assignment ? (
                                <AssignmentComposer
                                    asker={asker}
                                    parent={conversation.assignment.askedIn}
                                    attention={waiting.length > 0 && attention}
                                    stop={
                                        !archived && active && run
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
                            agents={agents.data}
                            messageField={messageField}
                            review={
                                review && {
                                    reference: review.reference,
                                    warning: reviewWarning,
                                    remove: () => {
                                        setReview(undefined);
                                        messageField.current?.focus();
                                    },
                                }
                            }
                            guidance={
                                target && {
                                    step: target.step,
                                    warning: stepWarning,
                                    remove: () => {
                                        setTarget(undefined);
                                        messageField.current?.focus();
                                    },
                                }
                            }
                            to={agent?.name ?? MIRA.name}
                            working={run?.agent ?? undefined}
                            channel={channel?.name}
                            voices={
                                channel && {
                                    leader: agent?.id ?? null,
                                    members: channel.members,
                                }
                            }
                            {...(!call && { voice })}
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
                            onSettings={() => setEditingChat(true)}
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
                        attached={attachments}
                        onAttach={addFile}
                        onClose={() => setSelectingFile(false)}
                    />
                )}
                {!archived && (editingChat || settingsOpen) && (
                    <ChatSettings
                        live={{ voice, display, onDisplayChange: setDisplay }}
                        destination={{ id, version: conversation.version }}
                        settings={stored}
                        choices={choices}
                        onClose={() => {
                            setEditingChat(false);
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
                        {selectedTab === "browser" && browserPane}
                        {selectedTab === "git" && (
                            <GitPanel
                                key={id}
                                target={{ kind: "chat", id }}
                                active={active}
                                readOnly={archived}
                            />
                        )}
                        {selectedTab === "assignments" && (
                            <AssignmentPanel
                                agents={agents.data}
                                onDiscuss={discuss}
                                currentFlows={run?.flows}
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
    // A workspace can replace the chat at narrow widths. Keep hang-up and
    // capture controls visible above both panes until the operator returns.
    return (
        <div className="flex min-h-0 min-w-0 flex-1 flex-col">
            {paneOpen && callBar}
            <div className="flex min-h-0 min-w-0 flex-1">{panels}</div>
        </div>
    );
}
