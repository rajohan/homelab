import type { MiraMessage, MiraReaction } from "@homelab/contracts/mira";
import { Badge, CopyTextButton, formatDateTime, IconButton, Markdown } from "@homelab/ui";
import { Bot, Square, Volume2 } from "lucide-react";

import { MIRA } from "./agentAppearance";
import { AgentPicture } from "./AgentPicture";
import { MessageAttachments } from "./MessageAttachments";
import { MessageReactions } from "./MessageReactions";
import { ReactionPicker } from "./ReactionPicker";
import { miraStatusTone } from "./statusTone";
import { useAgents } from "./useAgents";

/** Present the operator's messages and Mira's replies with their original text and state.
 * @returns A transcript entry with message-specific actions.
 */
export function ChatMessage({
    message,
    reactions,
    onReact,
    onReadAloud,
    reading = false,
}: {
    readonly message: MiraMessage;
    /** The emoji the message was given. */
    readonly reactions: readonly MiraReaction[];
    /** Give the operator's reaction with an emoji, or take it back. */
    readonly onReact?: ((emoji: string) => void) | undefined;
    readonly onReadAloud?: ((message: MiraMessage) => void) | undefined;
    readonly reading?: boolean;
}) {
    const user = message.role === "user";
    const written = message.agent?.toLowerCase();
    const agent = useAgents().data?.find(
        (entry) => !user && entry.name.toLowerCase() === written
    );
    if (!user && !message.content.trim() && message.attachmentIds.length === 0)
        return null;
    const mira = !user && !message.agent;
    const writer = user ? message.sender : (message.agent ?? MIRA.name);
    const label = user && !writer ? "Your message" : `${writer} message`;
    const reply = !user && Boolean(message.content) && message.state === "completed";
    // Who wrote it and when share the line above the message, so the line under it
    // holds the reactions and actions together.
    return (
        <article
            aria-label={label}
            className={`group flex min-w-0 flex-col ${user ? "items-end" : "items-start"}`}
        >
            <div
                className={`flex max-w-full min-w-0 items-center gap-2 ${writer ? "mb-2" : "mb-1"} ${user ? "" : "w-full"}`}
            >
                {writer && (
                    <span className="flex min-w-0 items-center gap-2 text-sm font-semibold text-primary-100">
                        {agent && <AgentPicture agent={agent} />}
                        {mira && <AgentPicture agent="mira" />}
                        {!agent && !mira && (
                            <Bot
                                size={18}
                                className="text-accent-300"
                                aria-hidden="true"
                            />
                        )}
                        <span className="truncate">{writer}</span>
                        {agent?.title && (
                            <Badge className="shrink-0">{agent.title}</Badge>
                        )}
                    </span>
                )}
                <span className="ml-auto flex shrink-0 items-center gap-1.5 text-xs text-primary-400">
                    {["failed", "interrupted"].includes(message.state) && (
                        <Badge tone={miraStatusTone(message.state)}>
                            {message.state.replaceAll("_", " ")}
                        </Badge>
                    )}
                    <time
                        dateTime={message.createdAt}
                        title={formatDateTime(message.createdAt)}
                    >
                        {formatDateTime(message.createdAt)}
                    </time>
                </span>
            </div>
            <div
                className={`min-w-0 text-primary-100 ${user ? "max-w-[90%] rounded-2xl rounded-br-md bg-surface-card px-4 py-2.5 sm:max-w-[84%]" : "w-full"}`}
            >
                {message.content && (
                    <Markdown externalImages={user && !message.sender ? "show" : "ask"}>
                        {message.content}
                    </Markdown>
                )}
                {message.attachmentIds.length > 0 && (
                    <MessageAttachments ids={message.attachmentIds} />
                )}
            </div>
            {(reactions.length > 0 || reply || onReact) && (
                <div
                    className={`mt-1.5 flex max-w-full flex-wrap items-center gap-1.5 text-xs text-primary-400 ${user ? "justify-end" : ""}`}
                >
                    <MessageReactions reactions={reactions} onToggle={onReact} />
                    {reply && (
                        <>
                            <CopyTextButton
                                iconOnly
                                text={message.content}
                                label="Copy reply"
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
                                />
                            )}
                        </>
                    )}
                    {onReact && (
                        <ReactionPicker
                            given={reactions.flatMap((reaction) =>
                                reaction.reactors.some((who) => who.kind === "operator")
                                    ? [reaction.emoji]
                                    : []
                            )}
                            onReact={onReact}
                            anchor={user ? "bottom end" : "bottom start"}
                        />
                    )}
                </div>
            )}
        </article>
    );
}
