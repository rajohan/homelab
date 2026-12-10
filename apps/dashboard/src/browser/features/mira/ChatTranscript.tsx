import type { MiraMessage, MiraReaction } from "@homelab/contracts/mira";
import {
    Button,
    type InfiniteScrollContinuation,
    InfiniteScrollTrigger,
    useOverlayScrollbars,
} from "@homelab/ui";
import { startOfTomorrow } from "date-fns";
import { ArrowDown } from "lucide-react";
import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";

import type { ChatDisplaySettings } from "./chatDisplay";
import { ChatMessage } from "./ChatMessage";
import { LiveChatActivity } from "./LiveChatActivity";

const NO_REACTIONS: readonly MiraReaction[] = [];

/**
 * Keep the transcript inside the workspace and follow new replies without moving a reader in history.
 * @returns A bounded, accessible message log with automatic history loading.
 */
export function ChatTranscript({
    messages,
    reactions,
    onReact,
    continuation,
    activity,
    display,
    currentRunId,
    onReadAloud,
    readingId,
    to = "Mira",
    channel,
}: {
    readonly onReadAloud?: ((message: MiraMessage) => void) | undefined;
    readonly readingId?: string | null;
    /** Who answers the conversation: an agent, or Mira. */
    readonly to?: string;
    /** The channel's name in a thread, whose agents all take part. */
    readonly channel?: string | undefined;
    readonly activity?: ReactNode;
    readonly currentRunId?: string | undefined;
    readonly display?: ChatDisplaySettings;
    readonly messages: MiraMessage[];
    /** The reactions of each message, by its id. */
    readonly reactions: ReadonlyMap<string, readonly MiraReaction[]>;
    /** Give the operator's reaction to a message, or take it back. */
    readonly onReact?: ((messageId: string, emoji: string) => void) | undefined;
    readonly continuation: InfiniteScrollContinuation;
}) {
    const viewport = useRef<HTMLDivElement>(null);
    useOverlayScrollbars(viewport);
    const content = useRef<HTMLDivElement>(null);
    const following = useRef(true);
    const [showJump, setShowJump] = useState(false);
    // The day the messages' times are read against, which moves on at midnight.
    const [today, setToday] = useState(() => new Date());
    useEffect(() => {
        const timer = setTimeout(
            () => setToday(new Date()),
            startOfTomorrow().getTime() - Date.now()
        );
        return () => clearTimeout(timer);
    }, [today]);
    const showActivity = (activityRef: MiraMessage["activity"]) =>
        Boolean(
            display?.showActivity &&
            activityRef &&
            activityRef.runId !== currentRunId &&
            (activityRef.notes || activityRef.tools)
        );
    const anchor = useRef<{
        element: HTMLElement;
        top: number;
        first: string | undefined;
    } | null>(null);
    const loadOlder = () => {
        const node = viewport.current;
        const element = content.current?.querySelector<HTMLElement>("[data-message-id]");
        if (!following.current && node && element)
            anchor.current = {
                element,
                top: element.getBoundingClientRect().top + node.scrollTop,
                first: messages[0]?.id,
            };
        continuation.onLoadMore();
    };
    const scrollToBottom = () => {
        const node = viewport.current;
        if (!node) return;
        following.current = true;
        anchor.current = null;
        node.scrollTop = node.scrollHeight;
        setShowJump(false);
    };
    useLayoutEffect(() => {
        const saved = anchor.current;
        const node = viewport.current;
        if (!node) return;
        if (following.current) node.scrollTop = node.scrollHeight;
        else if (saved && saved.first !== messages[0]?.id) {
            node.scrollTop +=
                saved.element.getBoundingClientRect().top + node.scrollTop - saved.top;
            anchor.current = null;
        }
        if (!continuation.loading) anchor.current = null;
    }, [messages, activity, continuation.loading]);
    useLayoutEffect(() => {
        const node = viewport.current;
        const body = content.current;
        if (!node || !body) return;
        // Streaming text, images and viewport resizing can change the height
        // independently of message arrival. Only follow an already-following reader.
        const resize = new ResizeObserver(() => {
            if (following.current) node.scrollTop = node.scrollHeight;
        });
        resize.observe(node);
        resize.observe(body);
        return () => resize.disconnect();
    }, []);
    return (
        <div className="relative flex min-h-0 flex-1 flex-col">
            <div
                ref={viewport}
                className="min-h-0 flex-1 overflow-x-hidden overflow-y-auto overscroll-contain [overflow-anchor:none]"
                role="log"
                aria-label="Conversation messages"
                aria-live="polite"
                aria-relevant="additions text"
                onScroll={(event) => {
                    const node = event.currentTarget;
                    following.current =
                        node.scrollHeight - node.clientHeight - node.scrollTop < 80;
                    setShowJump(!following.current);
                }}
            >
                <div
                    ref={content}
                    className="chat-column space-y-6 py-5 sm:space-y-8 sm:py-8"
                >
                    <InfiniteScrollTrigger
                        {...continuation}
                        rootRef={viewport}
                        itemCount={messages.length}
                        loadingLabel="Loading earlier messages..."
                        onLoadMore={loadOlder}
                    />
                    {messages.length === 0 && (
                        <p className="grid min-h-[min(32dvh,14rem)] place-items-center px-4 text-center text-lg font-medium tracking-tight text-primary-200">
                            {channel
                                ? `Start a conversation in #${channel}.`
                                : `Start a conversation with ${to}.`}
                        </p>
                    )}
                    {messages
                        .filter(
                            (message) =>
                                message.role === "user" ||
                                message.content.trim() ||
                                message.attachmentIds.length > 0 ||
                                showActivity(message.activity)
                        )
                        .map((message) => (
                            <div key={message.id} data-message-id={message.id}>
                                <ChatMessage
                                    message={message}
                                    reactions={reactions.get(message.id) ?? NO_REACTIONS}
                                    onReact={
                                        onReact && ((emoji) => onReact(message.id, emoji))
                                    }
                                    onReadAloud={onReadAloud}
                                    reading={readingId === message.id}
                                    today={today}
                                />
                                {display &&
                                    message.activity &&
                                    showActivity(message.activity) && (
                                        <div className="mt-2">
                                            <LiveChatActivity
                                                historicalRunId={message.activity.runId}
                                                display={display}
                                            />
                                        </div>
                                    )}
                            </div>
                        ))}
                    {activity}
                </div>
            </div>
            {showJump && (
                <div className="pointer-events-none absolute inset-x-0 bottom-3 flex justify-center">
                    <Button
                        className="pointer-events-auto shadow-lg"
                        variant="secondary"
                        size="sm"
                        onClick={scrollToBottom}
                    >
                        <ArrowDown size={16} aria-hidden="true" />
                        Back to bottom
                    </Button>
                </div>
            )}
        </div>
    );
}
