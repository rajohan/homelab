import type {
    MiraAgent,
    MiraAttachment,
    MiraReviewReference,
    MiraStepTarget,
} from "@homelab/contracts/mira";
import { IconButton, type MarkdownFieldHandle } from "@homelab/ui";
import { SlidersHorizontal, Target } from "lucide-react";
import { type ReactNode, type Ref, type RefObject, useRef, useState } from "react";

import { AttachmentPicker, type AttachmentPickerHandle } from "./AttachmentPicker";
import { ChatAgentsContext, ChatDraftContext } from "./chatAgents";
import { ChatCommandDialog } from "./ChatCommandDialog";
import { chatCommand, chatCommands, ChatCommandsContext } from "./chatCommands";
import { ChatEmojiPicker } from "./ChatEmojiPicker";
import { ComposerSurface } from "./ComposerSurface";
import { DashboardMarkdownField } from "./DashboardMarkdownField";
import { canSendMessage, MESSAGE_LIMIT, sendBlocked } from "./messageSend";
import { MiraVoice } from "./MiraVoice";
import { ReviewReference } from "./ReviewReference";
import { SendMessageButton } from "./SendMessageButton";
import { StepReference } from "./StepReference";
import { StopRunButton } from "./StopRunButton";
import type { MiraVoiceConnection } from "./voiceConnection";

/**
 * Keep drafting, attachments and send/stop actions together at the foot of the chat workspace.
 * @returns An accessible composer using the shared inputs and buttons at every viewport size.
 */
export function ChatComposer({
    agents,
    messageField,
    guidance,
    review,
    voice,
    transcript,
    welcome = false,
    onSettings,
    onModel,
    onMemory,
    onAssignments,
    taskId,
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
    readonly agents: readonly MiraAgent[] | undefined;
    readonly messageField?: RefObject<MarkdownFieldHandle | null>;
    readonly review?:
        | {
              readonly reference: MiraReviewReference;
              readonly warning: string | undefined;
              readonly remove: () => void;
          }
        | undefined;
    readonly guidance?:
        | {
              readonly step: MiraStepTarget["step"];
              readonly warning: string | undefined;
              readonly remove: () => void;
          }
        | undefined;
    /** Lets the browser beside the chat add a picture to this message. */
    readonly files?: Ref<AttachmentPickerHandle>;
    readonly voice?: MiraVoiceConnection;
    readonly transcript?: string;
    readonly welcome?: boolean;
    readonly onSettings: () => void;
    readonly onModel: () => void;
    readonly onMemory: () => void;
    readonly onAssignments: () => void;
    readonly taskId?: string | undefined;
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
    const internal = useRef<MarkdownFieldHandle>(null);
    const field = messageField ?? internal;
    const [dialog, setDialog] = useState<"help" | "goal">();
    // Writing in the box only hides a reply's suggestion: the field offers it again once
    // the box is empty. A sent message answers that reply, so its suggestion stays gone,
    // also while the conversation has yet to show the message.
    const [answered, setAnswered] = useState<string>();
    const offered =
        !guidance &&
        !review &&
        suggestion &&
        suggestion.id !== answered &&
        !active &&
        !sending
            ? suggestion.text
            : undefined;
    const recipient = channel ? `#${channel}` : to;
    let placeholder = `Message ${recipient}…`;
    if (active) placeholder = `Add guidance while ${working ?? to} works…`;
    if (review) placeholder = "What would you like to follow up on?";
    if (guidance) placeholder = "What should change about this step?";
    // Cancellation remains part of a terminal run's history, not a composer lock.
    const blocked = sendBlocked({ active, steerable, stopping, stopPending });
    const commands = chatCommands.filter(
        ({ key }) => key !== "/stop" || (active && !stopping && !stopPending)
    );
    const command = chatCommand(text);
    const local = command && (!command.goal || !!taskId);
    const canSend = local
        ? !uploading && !sending && commands.some(({ key }) => key === command.key)
        : canSendMessage({
              text,
              uploading,
              sending,
              blocked:
                  blocked ||
                  !!guidance?.warning ||
                  !!review?.warning ||
                  (!!command && (active || !!guidance || !!review)),
          });
    const actions = {
        "/goal": () => setDialog("goal"),
        "/help": () => setDialog("help"),
        "/settings": onSettings,
        "/model": onModel,
        "/files": onBrowse,
        "/memory": onMemory,
        "/assignments": onAssignments,
        "/stop": () => onStop?.(),
    };
    let goalHint = "Starts a linked task. Completing it archives this chat.";
    if (active) goalHint = "Finish or stop this run before starting a goal.";
    if (taskId)
        goalHint = "This chat already has a task. Open it to review or edit the goal.";
    return (
        <div
            data-editor-frame
            // The composer may take all the room the transcript gives up, below any panel
            // above it, so the attention slot shows whole; only a slot taller than that
            // room scrolls.
            className={
                welcome
                    ? "w-full"
                    : "chat-column min-h-0 overflow-y-auto pt-1 pb-[max(0.5rem,env(safe-area-inset-bottom))] sm:pb-4 [@media(max-height:28rem)]:py-1"
            }
        >
            {/* The slot sits outside the form, so its answers and dialogs never send the
                message. */}
            <ComposerSurface attention={attention}>
                {review && (
                    <ReviewReference
                        reference={review.reference}
                        warning={review.warning}
                        onRemove={review.remove}
                        disabled={sending}
                    />
                )}
                {guidance && (
                    <StepReference
                        step={guidance.step}
                        warning={guidance.warning}
                        onRemove={guidance.remove}
                        disabled={sending}
                    />
                )}
                {command?.goal && !review && (
                    <output className="mb-2 block px-2 text-sm text-primary-300">
                        {goalHint}
                    </output>
                )}
                <form
                    onSubmit={(event) => {
                        event.preventDefault();
                        if (!canSend) return;
                        if (local) {
                            if (!command.goal) onText("");
                            actions[command.key]();
                            return;
                        }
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
                        preventAdd={!!guidance}
                        controls={
                            <>
                                <ChatEmojiPicker
                                    onInsert={(text) => field.current?.insertText(text)}
                                    disabled={sending}
                                />
                                {voice && <MiraVoice voice={voice} />}
                                {taskId && (
                                    <IconButton
                                        icon={Target}
                                        label="View linked task"
                                        onClick={actions["/goal"]}
                                    />
                                )}
                                {welcome && (
                                    <IconButton
                                        icon={SlidersHorizontal}
                                        label="Chat settings"
                                        disabled={sending || uploading}
                                        onClick={onSettings}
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
                                          agents: (agents ?? []).filter(
                                              (agent) =>
                                                  agent.id === voices.leader ||
                                                  voices.members.includes(agent.id)
                                          ),
                                          mira: voices.leader === null,
                                          recipients: new Set([
                                              voices.leader,
                                              ...voices.members,
                                          ]).size,
                                      }
                                    : null
                            }
                        >
                            <ChatDraftContext value={text}>
                                <ChatCommandsContext
                                    value={commands.map((item) => ({
                                        ...item,
                                        run:
                                            item.key === "/stop" ||
                                            (item.key === "/goal" && !taskId)
                                                ? undefined
                                                : actions[item.key],
                                    }))}
                                >
                                    <DashboardMarkdownField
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
                                </ChatCommandsContext>
                            </ChatDraftContext>
                        </ChatAgentsContext>
                    </AttachmentPicker>
                </form>
            </ComposerSurface>
            {dialog && (
                <ChatCommandDialog
                    mode={dialog}
                    commands={commands}
                    taskId={taskId}
                    onClose={() => setDialog(undefined)}
                />
            )}
        </div>
    );
}
