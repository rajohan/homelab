import type { MiraAttachment } from "@homelab/contracts/mira";
import { IconButton, MarkdownField, type MarkdownFieldHandle } from "@homelab/ui";
import { SlidersHorizontal } from "lucide-react";
import { type ReactNode, type Ref, useRef, useState } from "react";

import { AttachmentPicker, type AttachmentPickerHandle } from "./AttachmentPicker";
import { ChatAgentsContext, ChatDraftContext } from "./chatAgents";
import { ChatEmojiPicker } from "./ChatEmojiPicker";
import { ComposerSurface } from "./ComposerSurface";
import { canSendMessage, MESSAGE_LIMIT, sendBlocked } from "./messageSend";
import { MiraVoice } from "./MiraVoice";
import { SendMessageButton } from "./SendMessageButton";
import { StopRunButton } from "./StopRunButton";
import { useAgents } from "./useAgents";
import type { MiraVoiceConnection } from "./voiceConnection";

/**
 * Keep drafting, attachments and send/stop actions together at the foot of the chat workspace.
 * @returns An accessible composer using the shared inputs and buttons at every viewport size.
 */
export function ChatComposer({
    voice,
    transcript,
    onSetup,
    text,
    onText,
    attachments,
    onAttachments,
    uploading,
    onUploading,
    sending,
    active = false,
    steerable = false,
    stopping = false,
    stopPending = false,
    onStop,
    onSend,
    onBrowse,
    to = "Mira",
    working,
    channel,
    voices,
    suggestion,
    attention,
    files,
}: {
    /** Lets the browser beside the chat add a picture to this message. */
    readonly files?: Ref<AttachmentPickerHandle>;
    readonly voice?: MiraVoiceConnection;
    readonly transcript?: string;
    readonly onSetup?: () => void;
    readonly text: string;
    readonly onText: (value: string) => void;
    readonly attachments: MiraAttachment[];
    readonly onAttachments: (files: MiraAttachment[]) => void;
    readonly uploading: boolean;
    readonly onUploading: (busy: boolean) => void;
    readonly sending: boolean;
    readonly active?: boolean;
    readonly steerable?: boolean;
    readonly stopping?: boolean;
    readonly stopPending?: boolean;
    readonly onStop?: () => void;
    /** Send the message: settles once it is accepted, or rejects when it could not be sent. */
    readonly onSend: () => Promise<unknown>;
    readonly onBrowse: () => void;
    /** Who answers the message: an agent, or Mira. */
    readonly to?: string;
    /** The agent the active run answers as, which in a channel may be another than `to`. */
    readonly working?: string | undefined;
    /** The channel's name in a thread, which the message goes to. */
    readonly channel?: string | undefined;
    /**
     * In a channel's thread, who answers in it: the thread's leader, none for Mira, and
     * the channel's members. A message names only them.
     */
    readonly voices?:
        | { readonly leader: string | null; readonly members: readonly string[] }
        | undefined;
    /** What the latest reply suggests sending next, and that reply's id. */
    readonly suggestion?: { readonly id: string; readonly text: string } | undefined;
    /** What needs the operator, docked on the composer's top edge. */
    readonly attention?: ReactNode;
}) {
    const field = useRef<MarkdownFieldHandle>(null);
    // Writing in the box only hides a reply's suggestion: the field offers it again once
    // the box is empty. A sent message answers that reply, so its suggestion stays gone,
    // also while the conversation has yet to show the message.
    const [answered, setAnswered] = useState<string>();
    const offered =
        suggestion && suggestion.id !== answered && !active && !sending
            ? suggestion.text
            : undefined;
    const agents = useAgents();
    const recipient = channel ? `#${channel}` : to;
    const placeholder = active
        ? `Add guidance while ${working ?? to} works…`
        : `Message ${recipient}…`;
    // Cancellation remains part of a terminal run's history, not a composer lock.
    const blocked = sendBlocked({ active, steerable, stopping, stopPending });
    const canSend = canSendMessage({ text, uploading, sending, blocked });
    return (
        <div
            data-editor-frame
            // The composer may take all the room the transcript gives up, below any panel
            // above it, so the attention slot shows whole; only a slot taller than that
            // room scrolls.
            className={
                onSetup
                    ? "w-full"
                    : "chat-column min-h-0 overflow-y-auto pt-1 pb-[max(0.5rem,env(safe-area-inset-bottom))] sm:pb-4 [@media(max-height:28rem)]:py-1"
            }
        >
            {/* The slot sits outside the form, so its answers and dialogs never send the
                message. */}
            <ComposerSurface attention={attention}>
                <form
                    onSubmit={(event) => {
                        event.preventDefault();
                        if (!canSend) return;
                        setAnswered(suggestion?.id);
                        // A message that could not be sent answers nothing, so the
                        // suggestion is offered again once the box is empty.
                        void onSend().catch(() => setAnswered(undefined));
                    }}
                >
                    {transcript && (
                        <p
                            className="px-2 text-sm wrap-anywhere text-primary-200"
                            aria-label="Voice transcript"
                            aria-live="polite"
                        >
                            {transcript}
                        </p>
                    )}
                    <AttachmentPicker
                        compact
                        handle={files}
                        value={attachments}
                        onChange={onAttachments}
                        onBusyChange={onUploading}
                        onBrowse={onBrowse}
                        disabled={sending || blocked}
                        controls={
                            <>
                                <ChatEmojiPicker
                                    onInsert={(text) => field.current?.insertText(text)}
                                    disabled={sending}
                                />
                                {voice && <MiraVoice voice={voice} />}
                                {onSetup && (
                                    <IconButton
                                        icon={SlidersHorizontal}
                                        label="Chat settings"
                                        disabled={sending || uploading}
                                        onClick={onSetup}
                                    />
                                )}
                            </>
                        }
                        actions={
                            <>
                                {active && (
                                    <StopRunButton
                                        stopping={stopping}
                                        pending={stopPending}
                                        onStop={onStop}
                                    />
                                )}
                                <SendMessageButton busy={sending} disabled={!canSend} />
                            </>
                        }
                    >
                        {/* A message names agents only in a channel's thread. */}
                        <ChatAgentsContext
                            value={
                                voices
                                    ? {
                                          agents: (agents.data ?? []).filter(
                                              (agent) =>
                                                  agent.id === voices.leader ||
                                                  voices.members.includes(agent.id)
                                          ),
                                          mira: voices.leader === null,
                                      }
                                    : null
                            }
                        >
                            <ChatDraftContext value={text}>
                                <MarkdownField
                                    label={`Message ${recipient}`}
                                    chat
                                    maxLength={MESSAGE_LIMIT}
                                    ref={field}
                                    value={text}
                                    onChange={onText}
                                    suggestion={offered}
                                    canSubmitOnEnter={canSend}
                                    disabled={sending}
                                    placeholder={
                                        blocked
                                            ? "Draft a message for when this run finishes…"
                                            : placeholder
                                    }
                                />
                            </ChatDraftContext>
                        </ChatAgentsContext>
                    </AttachmentPicker>
                </form>
            </ComposerSurface>
        </div>
    );
}
