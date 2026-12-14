import type { MiraAgent, MiraMessage, MiraReaction } from "@homelab/contracts/mira";
import { Badge, CopyTextButton, formatDateTime, IconButton, Markdown } from "@homelab/ui";
import { Bot, Square, Volume2 } from "lucide-react";

import { AGENT_COLORS, agentPicture, MIRA, OPERATOR } from "./agentAppearance";
import { AgentPicture } from "./AgentPicture";
import { conversationTime } from "./conversationTime";
import { fallbackLine } from "./fallbackText";
import { MESSAGE_ACTION } from "./messageAction";
import { MessageAttachments } from "./MessageAttachments";
import { MessageReactions } from "./MessageReactions";
import { ReactionPicker } from "./ReactionPicker";
import { miraStatusTone } from "./statusTone";

/** Present the operator's messages and Mira's replies with their original text and state.
 * @returns A transcript entry with message-specific actions.
 */
export function ChatMessage({
    message,
    agents,
    reactions,
    onReact,
    onReadAloud,
    reading = false,
    today,
}: {
    readonly message: MiraMessage;
    readonly agents: ReadonlyMap<string, MiraAgent>;
    /** The emoji the message was given. */
    readonly reactions: readonly MiraReaction[];
    /** Give the operator's reaction with an emoji, or take it back. */
    readonly onReact?: ((emoji: string) => void) | undefined;
    readonly onReadAloud?: ((message: MiraMessage) => void) | undefined;
    readonly reading?: boolean;
    /** The present, which decides whether the message's time shows its day. */
    readonly today: Date;
}) {
    const user = message.role === "user";
    // A message Mira or an agent wrote to another agent shows the writer's picture too.
    const writer = user ? message.sender : (message.agent ?? MIRA.name);
    const mira = user ? writer === MIRA.name : !message.agent;
    const agent = writer && !mira ? agents.get(writer.toLowerCase()) : undefined;
    const label = user && !writer ? "Your message" : `${writer} message`;
    // The writer's title, which Mira has as team lead as the sidebar shows it, in the
    // colour of the writer's picture.
    const title = mira ? MIRA.title : agent?.title;
    const tint = mira
        ? MIRA.className
        : agent && AGENT_COLORS[agentPicture(agent).color].className;
    const completed = !user && Boolean(message.content) && message.state === "completed";
    const buttons = completed || Boolean(onReact);
    // Every message is a bubble, the operator's own in the card colour on the right and
    // a reply tinted on the left. The author stays together when the time and
    // actions need a second line. Reactions follow under the bubble.
    return (
        <article
            aria-label={label}
            className={`flex min-w-0 flex-col ${user ? "items-end" : "items-start"}`}
        >
            <div
                className={`min-w-0 rounded-2xl px-4 py-2.5 text-primary-100 ${user ? "max-w-[90%] rounded-br-md bg-surface-card sm:max-w-[84%]" : "max-w-full rounded-bl-md bg-accent-950"}`}
            >
                <div
                    className={`mb-1.5 flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5 ${buttons ? "-mt-1 -mr-1.25" : ""}`}
                >
                    {/* The operator's own messages are signed "You" as the owner, so every
                        bubble names who wrote it the same way. */}
                    {user && !writer && (
                        <span className="flex max-w-full min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-sm font-semibold text-primary-100">
                            <AgentPicture agent="operator" />
                            <span className="truncate">{OPERATOR.name}</span>
                            <Badge
                                className={`shrink-0 text-white ${OPERATOR.className}`}
                            >
                                {OPERATOR.title}
                            </Badge>
                        </span>
                    )}
                    {writer && (
                        <span className="flex max-w-full min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-sm font-semibold text-primary-100">
                            {agent && <AgentPicture agent={agent} />}
                            {mira && <AgentPicture agent="mira" />}
                            {!agent && !mira && (
                                <Bot
                                    size={18}
                                    className="text-accent-300"
                                    aria-hidden="true"
                                />
                            )}
                            <span className="min-w-0 wrap-anywhere">{writer}</span>
                            {title && (
                                <Badge className={`shrink-0 text-white ${tint ?? ""}`}>
                                    {title}
                                </Badge>
                            )}
                        </span>
                    )}
                    <div className="flex min-w-0 grow flex-wrap items-center gap-x-2 gap-y-0.5">
                        <span className="flex flex-wrap items-center gap-1.5 text-xs text-primary-400">
                            <time
                                dateTime={message.createdAt}
                                title={formatDateTime(message.createdAt)}
                            >
                                {conversationTime(message.createdAt, today, "message")}
                            </time>
                            {["failed", "interrupted"].includes(message.state) && (
                                <Badge tone={miraStatusTone(message.state)}>
                                    {message.state.replaceAll("_", " ")}
                                </Badge>
                            )}
                        </span>
                        {buttons && (
                            <span className="ml-auto flex shrink-0 items-center">
                                {onReact && (
                                    <ReactionPicker
                                        given={reactions.flatMap((reaction) =>
                                            reaction.reactors.some(
                                                (who) => who.kind === "operator"
                                            )
                                                ? [reaction.emoji]
                                                : []
                                        )}
                                        onReact={onReact}
                                        anchor={user ? "bottom end" : "bottom start"}
                                    />
                                )}
                                {completed && (
                                    <>
                                        <CopyTextButton
                                            iconOnly
                                            text={message.content}
                                            label="Copy reply"
                                            className={MESSAGE_ACTION}
                                        />
                                        {onReadAloud && (
                                            <IconButton
                                                icon={reading ? Square : Volume2}
                                                label={
                                                    reading
                                                        ? "Stop reading this message"
                                                        : "Read aloud"
                                                }
                                                onClick={() => onReadAloud(message)}
                                                className={MESSAGE_ACTION}
                                            />
                                        )}
                                    </>
                                )}
                            </span>
                        )}
                    </div>
                </div>
                {message.content && (
                    <Markdown externalImages={user && !message.sender ? "show" : "ask"}>
                        {message.content}
                    </Markdown>
                )}
                {message.attachmentIds.length > 0 && (
                    <MessageAttachments ids={message.attachmentIds} />
                )}
            </div>
            {reactions.length > 0 && (
                <div className={`mt-1.5 flex max-w-full ${user ? "justify-end" : ""}`}>
                    <MessageReactions
                        agents={agents}
                        reactions={reactions}
                        onToggle={onReact}
                    />
                </div>
            )}
            {!user && message.fallback && (
                <p className="mt-1.5 text-xs text-primary-400">
                    {fallbackLine(message.fallback)}
                </p>
            )}
        </article>
    );
}
