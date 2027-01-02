import type { MiraAgent, MiraMessage, MiraReaction } from "@homelab/contracts/mira";
import { Badge, CopyTextButton, formatDateTime, IconButton, Markdown } from "@homelab/ui";
import { Bot, Phone, Square, Volume2 } from "lucide-react";
import { useState } from "react";

import { AGENT_COLORS, agentPicture, MIRA, OPERATOR } from "./agentAppearance";
import { AgentPicture } from "./AgentPicture";
import { conversationTime } from "./conversationTime";
import { fallbackLine } from "./fallbackText";
import { GuidanceReceipt } from "./GuidanceReceipt";
import { MESSAGE_ACTION } from "./messageAction";
import { MessageAttachments } from "./MessageAttachments";
import { MessageReactions } from "./MessageReactions";
import { ReactionPicker } from "./ReactionPicker";
import { ReviewReference } from "./ReviewReference";
import { miraStatusTone } from "./statusTone";
import { StepReference } from "./StepReference";

/** Present the operator's messages and Mira's replies with their original text and state.
 * @returns A transcript entry with message-specific actions.
 */
export function ChatMessage({
    message,
    readBack,
    agents,
    reactions,
    onReact,
    onReadAloud,
    reading = false,
    today,
}: {
    readonly message: MiraMessage;
    readonly readBack: MiraMessage | undefined;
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
    const [showSpeech, setShowSpeech] = useState(false);
    const version = (showSpeech && readBack) || message;
    const user = message.role === "user";
    const attachmentWidth = user ? "w-184" : "w-full";
    // A message Mira or an agent wrote to another agent shows the writer's picture too.
    const writer = user ? message.sender : (message.agent ?? MIRA.name);
    const mira = user ? writer === MIRA.name : !message.agent;
    const agent = writer && !mira ? agents.get(writer.toLowerCase()) : undefined;
    const label = user && !writer ? "Your message" : `${writer} message`;
    // The writer's title, which Mira has as team lead as the sidebar shows it, in the
    // colour of the writer's picture.
    const personal = user && !writer;
    const author = mira ? MIRA : undefined;
    const speaker = personal ? OPERATOR : author;
    const title = speaker?.title ?? agent?.title;
    const tint =
        speaker?.className ??
        (agent && AGENT_COLORS[agentPicture(agent).color].className);
    const completed = !user && Boolean(message.content) && message.state === "completed";
    const buttons = completed || Boolean(onReact);
    const actions = buttons && (
        <fieldset
            aria-label={label + " actions"}
            className="inline-flex min-w-0 shrink-0 items-center gap-0.5"
        >
            {onReact && (
                <ReactionPicker
                    given={reactions.flatMap((reaction) =>
                        reaction.reactors.some((who) => who.kind === "operator")
                            ? [reaction.emoji]
                            : []
                    )}
                    onReact={onReact}
                    anchor="bottom end"
                />
            )}
            {completed && (
                <>
                    <CopyTextButton
                        iconOnly
                        text={version.content}
                        label="Copy reply"
                        className={MESSAGE_ACTION}
                    />
                    {onReadAloud && (
                        <IconButton
                            icon={reading ? Square : Volume2}
                            label={reading ? "Stop reading this message" : "Read aloud"}
                            onClick={() =>
                                onReadAloud({ ...message, content: version.content })
                            }
                            className={MESSAGE_ACTION}
                        />
                    )}
                </>
            )}
        </fieldset>
    );
    const given = reactions.length > 0 && (
        <div className={`flex max-w-full min-w-0 ${user ? "justify-end" : ""}`}>
            <MessageReactions agents={agents} reactions={reactions} onToggle={onReact} />
        </div>
    );
    // Keep response controls inside their own message, including at touch sizes.
    // The right-hand bubble also distinguishes instructions from another agent.
    return (
        <article
            aria-label={label}
            className={`@container/message flex min-w-0 flex-col ${user ? "items-end" : "items-start"}`}
        >
            <div
                data-reply={!user || undefined}
                className={`min-w-0 text-primary-100 ${user ? "max-w-[90%] rounded-[1.25rem] rounded-br-md bg-accent-400/10 p-3 ring-1 ring-accent-300/10 ring-inset sm:max-w-[84%] sm:px-4" : "w-full rounded-[1.25rem] rounded-bl-md bg-white/3 p-3 ring-1 ring-white/7 ring-inset sm:px-4"}`}
            >
                <div className="mb-2 grid min-w-0 grid-cols-[minmax(0,1fr)_auto] items-start gap-x-1.5 gap-y-1 @min-[21rem]/message:flex @min-[21rem]/message:justify-between">
                    <div
                        className={
                            personal
                                ? "flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1"
                                : "contents @min-[21rem]/message:flex @min-[21rem]/message:min-w-0 @min-[21rem]/message:flex-wrap @min-[21rem]/message:items-center @min-[21rem]/message:gap-1 @min-[23rem]/message:gap-x-2"
                        }
                    >
                        <span className="flex min-w-0 items-start gap-1.5 text-sm font-semibold text-primary-100">
                            {personal && <AgentPicture agent="operator" />}
                            {agent && <AgentPicture agent={agent} />}
                            {mira && <AgentPicture agent="mira" />}
                            {!personal && !agent && !mira && (
                                <Bot
                                    size={18}
                                    aria-hidden="true"
                                    className="shrink-0 text-accent-300"
                                />
                            )}
                            <span className="min-w-0 wrap-anywhere">
                                {writer || OPERATOR.name}
                            </span>
                        </span>
                        <span
                            className={
                                personal
                                    ? "contents"
                                    : "col-span-2 row-start-2 flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 @min-[21rem]/message:contents"
                            }
                        >
                            {title && (
                                <Badge className={`text-white ${tint ?? ""}`}>
                                    {title}
                                </Badge>
                            )}
                            <span className="flex flex-wrap items-center gap-1 text-xs text-primary-400">
                                <span className="inline-flex items-center gap-1">
                                    <time
                                        dateTime={message.createdAt}
                                        title={formatDateTime(message.createdAt)}
                                    >
                                        {conversationTime(
                                            message.createdAt,
                                            today,
                                            "message"
                                        )}
                                    </time>
                                    {readBack ? (
                                        <button
                                            type="button"
                                            aria-label="Spoken version"
                                            aria-pressed={showSpeech}
                                            title={
                                                showSpeech
                                                    ? "Show written reply"
                                                    : "Show spoken version"
                                            }
                                            onClick={() => setShowSpeech(!showSpeech)}
                                            className="-my-1.5 inline-flex size-6 items-center justify-center rounded-md hover:bg-white/10 hover:text-white aria-pressed:bg-accent-400/15 aria-pressed:text-accent-200"
                                        >
                                            <Phone size={13} aria-hidden="true" />
                                        </button>
                                    ) : (
                                        message.speechId && (
                                            <>
                                                <Phone size={13} aria-hidden="true" />
                                                <span className="sr-only">
                                                    Spoken during a call
                                                </span>
                                            </>
                                        )
                                    )}
                                </span>
                                {message.delivery ? (
                                    <GuidanceReceipt message={message} />
                                ) : (
                                    ["failed", "interrupted"].includes(message.state) && (
                                        <Badge tone={miraStatusTone(message.state)}>
                                            {message.state.replaceAll("_", " ")}
                                        </Badge>
                                    )
                                )}
                            </span>
                        </span>
                    </div>
                    {buttons && (
                        <div
                            data-reply-actions=""
                            className="col-start-2 row-start-1 -me-2 -mt-2 -mb-1.5 shrink-0 self-start sm:pointer-fine:-me-1.5 sm:pointer-fine:-mt-1 sm:pointer-fine:-mb-1"
                        >
                            {actions}
                        </div>
                    )}
                </div>
                {message.followUp && <ReviewReference reference={message.followUp} />}
                {message.delivery?.step && <StepReference step={message.delivery.step} />}
                {version.speechId ? (
                    <p className="wrap-anywhere whitespace-pre-wrap">{version.content}</p>
                ) : (
                    message.content && (
                        <Markdown
                            externalImages={user && !message.sender ? "show" : "ask"}
                        >
                            {message.content}
                        </Markdown>
                    )
                )}
                {message.attachmentIds.length > 0 && (
                    <div
                        className={
                            "mt-3 max-w-full " +
                            (message.attachmentIds.length === 1
                                ? "w-100"
                                : attachmentWidth)
                        }
                    >
                        <MessageAttachments ids={message.attachmentIds} />
                    </div>
                )}
            </div>
            {reactions.length > 0 && <div className="mt-1.5 max-w-full">{given}</div>}
            {!user && message.fallback && (
                <p className="mt-1.5 text-xs text-primary-400">
                    {fallbackLine(message.fallback)}
                </p>
            )}
        </article>
    );
}
