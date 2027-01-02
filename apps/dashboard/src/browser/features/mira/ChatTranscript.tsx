import type { MiraAgent, MiraMessage, MiraReaction } from "@homelab/contracts/mira";
import {
    Button,
    type InfiniteScrollContinuation,
    InfiniteScrollTrigger,
    useClock,
} from "@homelab/ui";
import { ArrowDown } from "lucide-react";
import {
    type ReactNode,
    useEffect,
    useEffectEvent,
    useLayoutEffect,
    useRef,
    useState,
    useSyncExternalStore,
} from "react";

import { groupReadbacks } from "./call/callReadbacks";
import type { LiveCall } from "./call/liveCall";
import { ChatMessage } from "./ChatMessage";

// Reveal a step without scrolling an outer panel. A resize can run after
// React commits, so use the same target when the bottom follower wakes up.
function showStep(log: HTMLElement, header: HTMLElement) {
    const panel = header.closest("[data-chat-work]");
    if (
        !panel ||
        !log.contains(header) ||
        header.getAttribute("aria-expanded") !== "true"
    )
        return false;
    const bounds = log.getBoundingClientRect();
    const area = panel.getBoundingClientRect();
    const start = bounds.top + 4;
    const bar =
        header.offsetHeight +
        (panel.querySelector<HTMLElement>("[data-step-tabs]")?.offsetHeight ?? 0);
    const room = bounds.height - bar - 8;
    const step = panel.querySelector<HTMLElement>('[aria-current="step"],[data-stopped]');
    if (area.height <= bounds.height - 8) {
        if (area.top < start) log.scrollTop += area.top - start;
        else if (area.bottom > bounds.bottom - 4)
            log.scrollTop += area.bottom - bounds.bottom + 4;
    } else if (step && room >= 24) {
        const rect = step.getBoundingClientRect();
        const top = start + bar;
        if (rect.top < top || rect.bottom > bounds.bottom - 4 || area.top > start) {
            log.scrollTop += Math.max(
                area.top - start,
                rect.top - top - Math.min(24, Math.max(0, room - rect.height))
            );
        }
    } else log.scrollTop += area.top - start;
    return true;
}

const NO_REACTIONS: readonly MiraReaction[] = [];
const noSpeech = (): MiraMessage[] | null => null;
const subscribeNone = () => () => {};

function withSpeech(stored: MiraMessage[], speech: MiraMessage[] | null) {
    if (!speech || speech.length === 0) return stored;
    const received = new Set(stored.map((message) => message.speechId));
    return [...stored, ...speech.filter((line) => !received.has(line.id))];
}

/** What makes the operator move through the transcript, unlike following new replies. */
const READER_SCROLL = ["wheel", "touchmove", "keydown"] as const;

/**
 * Keep the transcript inside the workspace and follow new replies without moving a reader in history.
 * A New divider can mark the first unread message, and the transcript tells when its end,
 * after the newest message, is in view and when the operator scrolls it.
 * @returns A bounded, accessible message log with automatic history loading.
 */
export function ChatTranscript({
    messages: stored,
    call,
    agents,
    reactions,
    onReact,
    continuation,
    activity,
    onReadAloud,
    readingId,
    to = "Mira",
    channel,
    focus,
    newFrom,
    onEndInView,
    onReaderScroll,
    onBrowserLink,
}: {
    readonly onBrowserLink?: ((href: string) => void) | undefined;
    readonly onReadAloud?: ((message: MiraMessage) => void) | undefined;
    readonly readingId?: string | null;
    /** Who answers the conversation: an agent, or Mira. */
    readonly to?: string;
    /** The channel's name in a thread, whose agents all take part. */
    readonly channel?: string | undefined;
    /** One row with run details, activity, files and Git. */
    readonly activity?: ReactNode;
    readonly messages: MiraMessage[];
    readonly call?: LiveCall | undefined;
    readonly agents: readonly MiraAgent[] | undefined;
    /** The reactions of each message, by its id. */
    readonly reactions: ReadonlyMap<string, readonly MiraReaction[]>;
    /** Give the operator's reaction to a message, or take it back. */
    readonly onReact?: ((messageId: string, emoji: string) => void) | undefined;
    readonly continuation: InfiniteScrollContinuation;
    /** A message to scroll to and mark, loading at most 20 older pages to find it. */
    readonly focus?: string | undefined;
    /** The first unread message, which a New divider goes above. */
    readonly newFrom?: string | undefined;
    /** The end of the newest message came into view or left it, or the transcript was
     * hidden. */
    readonly onEndInView?: (inView: boolean) => void;
    /** The operator scrolled with a wheel, touch or keys. */
    readonly onReaderScroll?: () => void;
}) {
    const speech = useSyncExternalStore(
        call?.subscribe ?? subscribeNone,
        call?.spoken ?? noSpeech
    );
    const messages = withSpeech(stored, speech);
    const byName = new Map(agents?.map((agent) => [agent.name.toLowerCase(), agent]));
    const viewport = useRef<HTMLDivElement>(null);
    const readingSteps = useRef<HTMLButtonElement | null>(null);
    const content = useRef<HTMLDivElement>(null);
    const end = useRef<HTMLDivElement>(null);
    const following = useRef(true);
    const [showJump, setShowJump] = useState(false);
    const today = useClock("day");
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
        readingSteps.current = null;
        anchor.current = null;
        node.focus({ preventScroll: true });
        node.scrollTop = node.scrollHeight;
        setShowJump(false);
    };
    useLayoutEffect(() => {
        const saved = anchor.current;
        const node = viewport.current;
        if (!node) return;
        if (following.current && !readingSteps.current)
            node.scrollTop = node.scrollHeight;
        else if (saved && saved.first !== messages[0]?.id) {
            node.scrollTop +=
                saved.element.getBoundingClientRect().top + node.scrollTop - saved.top;
            anchor.current = null;
        }
        if (!continuation.loading) anchor.current = null;
    }, [messages, activity, continuation.loading]);
    const sought = useRef<{ id: string; pages: number; found: boolean }>(null);
    const loadEarlier = useEffectEvent(() => continuation.onLoadMore());
    useLayoutEffect(() => {
        if (!focus) {
            sought.current = null;
            return;
        }
        if (sought.current?.id !== focus)
            sought.current = { id: focus, pages: 0, found: false };
        const search = sought.current;
        if (search.found) return;
        const element = content.current?.querySelector<HTMLElement>(
            `[data-message-id="${CSS.escape(focus)}"]`
        );
        if (element) {
            search.found = true;
            readingSteps.current = null;
            following.current = false;
            element.scrollIntoView({ block: "center" });
        } else if (
            continuation.hasMore &&
            !continuation.loading &&
            !continuation.error &&
            search.pages < 20
        ) {
            search.pages += 1;
            loadEarlier();
        }
    }, [focus, messages, continuation.hasMore, continuation.loading, continuation.error]);
    useLayoutEffect(() => {
        const node = viewport.current;
        const body = content.current;
        if (!node || !body) return;
        // Streaming text, images and viewport resizing can change the height
        // independently of message arrival. Only follow an already-following reader.
        const resize = new ResizeObserver(() => {
            const reader = readingSteps.current;
            if (reader && showStep(node, reader)) return;
            readingSteps.current = null;
            if (following.current) node.scrollTop = node.scrollHeight;
        });
        resize.observe(node);
        resize.observe(body);
        return () => resize.disconnect();
    }, []);
    const { shown, spoken } = groupReadbacks(
        messages.filter(
            (message) =>
                message.role === "user" ||
                message.content.trim() ||
                message.attachmentIds.length > 0
        ),
        reactions,
        focus
    );
    const newest = shown.at(-1)?.id;
    const endInView = useEffectEvent((inView: boolean) => onEndInView?.(inView));
    const readerScroll = useEffectEvent(() => onReaderScroll?.());
    useEffect(() => {
        const node = viewport.current;
        const marker = end.current;
        if (!node || !marker) return;
        // A hidden transcript, such as one behind the workspace pane, does not intersect.
        const observer = new IntersectionObserver(
            ([entry]) => endInView(entry?.isIntersecting ?? false),
            { root: node, rootMargin: "0px 0px 80px 0px" }
        );
        observer.observe(marker);
        return () => observer.disconnect();
    }, [newest]);
    useEffect(() => {
        const node = viewport.current;
        if (!node) return;
        const scrolled = () => {
            readingSteps.current = null;
            readerScroll();
        };
        for (const type of READER_SCROLL)
            node.addEventListener(type, scrolled, { passive: true });
        return () => {
            for (const type of READER_SCROLL) node.removeEventListener(type, scrolled);
        };
    }, []);
    // The divider goes above the first unread message shown, which may follow a hidden one.
    const divider = newFrom && shown.find((message) => message.id >= newFrom)?.id;
    return (
        <div className="@container-size relative flex min-h-0 flex-1 flex-col">
            <div
                ref={viewport}
                className="relative min-h-0 flex-1 scroll-pb-16 overflow-x-hidden overflow-y-auto overscroll-contain [overflow-anchor:none] focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300"
                role="log"
                tabIndex={0}
                aria-label="Conversation messages"
                aria-live="polite"
                aria-relevant="additions text"
                onClickCapture={(event) => {
                    if (!(event.target instanceof Element)) return;
                    const link = event.target.closest<HTMLAnchorElement>(
                        '[data-reply] a[title="Open in chat browser"][target="_blank"]'
                    );
                    if (
                        link &&
                        onBrowserLink &&
                        event.button === 0 &&
                        !event.defaultPrevented &&
                        !event.altKey &&
                        !event.ctrlKey &&
                        !event.metaKey &&
                        !event.shiftKey &&
                        (link.protocol === "https:" || link.protocol === "http:") &&
                        !link.username &&
                        !link.password
                    ) {
                        event.preventDefault();
                        onBrowserLink(link.href);
                        return;
                    }
                    const tab = event.target.closest("[data-step-tabs]");
                    const header = tab
                        ? tab
                              .closest("[data-chat-work]")
                              ?.querySelector<HTMLButtonElement>("button[data-steps]")
                        : event.target.closest<HTMLButtonElement>(
                              "button[data-work-action]"
                          );
                    if (!header) return;
                    const log = event.currentTarget;
                    const expand =
                        !!tab ||
                        (header.dataset.steps !== undefined &&
                            header.getAttribute("aria-expanded") !== "true");
                    readingSteps.current = expand ? header : null;
                    if (expand)
                        requestAnimationFrame(() => {
                            if (
                                readingSteps.current === header &&
                                showStep(log, header)
                            ) {
                                const near =
                                    log.scrollHeight - log.clientHeight - log.scrollTop <
                                    80;
                                following.current = near;
                                setShowJump(!near);
                            }
                        });
                }}
                onScroll={(event) => {
                    const node = event.currentTarget;
                    following.current =
                        node.scrollHeight - node.clientHeight - node.scrollTop < 80;
                    setShowJump(!following.current);
                }}
            >
                <div
                    ref={content}
                    className="chat-column space-y-5 py-4 sm:space-y-6 sm:py-6 [@media(max-height:28rem)]:py-2"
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
                    {shown.map((message) => (
                        <div
                            key={message.speechId ?? message.id}
                            data-message-id={message.id}
                            data-focused={message.id === focus ? "true" : undefined}
                            className="rounded-xl data-focused:outline-2 data-focused:outline-offset-8 data-focused:outline-accent-400/50"
                        >
                            {message.id === divider && (
                                <p className="mb-6 flex items-center gap-3 text-xs font-semibold text-accent-300 sm:mb-8">
                                    <span
                                        aria-hidden="true"
                                        className="h-px flex-1 bg-accent-500/60"
                                    />
                                    <span>
                                        New<span className="sr-only"> messages</span>
                                    </span>
                                    <span
                                        aria-hidden="true"
                                        className="h-px flex-1 bg-accent-500/60"
                                    />
                                </p>
                            )}
                            <ChatMessage
                                agents={byName}
                                message={message}
                                readBack={spoken.get(message.id)}
                                reactions={reactions.get(message.id) ?? NO_REACTIONS}
                                onReact={
                                    message.speechId && message.state === "streaming"
                                        ? undefined
                                        : onReact &&
                                          ((emoji) => onReact(message.id, emoji))
                                }
                                onReadAloud={onReadAloud}
                                reading={readingId === message.id}
                                today={today}
                            />
                            {message.id === newest && (
                                <div ref={end} aria-hidden="true" />
                            )}
                        </div>
                    ))}
                    {activity && (
                        <div className="-mt-3 empty:hidden has-[[data-chat-work]:empty]:hidden sm:-mt-4">
                            {activity}
                        </div>
                    )}
                </div>
            </div>
            {showJump && (
                <div className="pointer-events-none absolute inset-x-0 bottom-3 flex justify-center">
                    <Button
                        className="motion-safe:animate-jump-in pointer-events-auto rounded-full px-4"
                        variant="floating"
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
